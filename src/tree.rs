//! What a scan found: every folder with its files, added up from the bottom and sorted by size.

use std::collections::HashSet;
use std::hash::{BuildHasherDefault, Hasher};

pub type FolderId = u32;
pub const ROOT: FolderId = 0;
const NONE: u32 = u32::MAX;

/// Kept small (32 bytes): a system disk has well over a million of these.
pub struct File {
    pub size: u64,
    /// Space taken on the disk: smaller than `size` when compressed or only in the cloud.
    pub disk: u64,
    /// Same number in two places: a hard link. 0 when the file system does not tell.
    pub(crate) id: u64,
    name_at: u32,
    name_len: u16,
    /// A hard link already counted somewhere else, which adds nothing here.
    pub repeated: bool,
}

#[derive(Default)]
pub struct Folder {
    pub name: Box<str>,
    parent: u32,
    pub folders: Vec<FolderId>,
    pub files: Vec<File>,
    names: String,
    pub size: u64,
    pub disk: u64,
    pub file_count: u64,
    pub folder_count: u64,
    pub no_access: bool,
    /// A junction or symbolic link, never entered: what it points at is counted where it really is.
    pub link: bool,
}

impl Folder {
    pub fn new(name: Box<str>, parent: Option<FolderId>, link: bool) -> Self {
        Folder { name, parent: parent.unwrap_or(NONE), link, ..Default::default() }
    }

    pub fn parent(&self) -> Option<FolderId> {
        (self.parent != NONE).then_some(self.parent)
    }

    pub fn file_name(&self, f: &File) -> &str {
        &self.names[f.name_at as usize..][..f.name_len as usize]
    }

    pub fn add_file(&mut self, name: &str, size: u64, disk: u64, id: u64) {
        let name_at = self.names.len() as u32;
        self.names.push_str(name);
        self.files.push(File { size, disk, id, name_at, name_len: name.len() as u16, repeated: false });
    }

    /// Takes over what was read of this folder in another thread.
    pub(crate) fn take_files(&mut self, read: Folder) {
        self.files = read.files;
        self.names = read.names;
        self.files.shrink_to_fit();
        self.names.shrink_to_fit();
        self.no_access = read.no_access;
    }
}

/// A file found by its size: where it is and how much it takes.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Found {
    pub disk: u64,
    pub folder: FolderId,
    pub index: u32,
}

#[derive(Default)]
pub struct Tree {
    pub folders: Vec<Folder>,
    /// Used on the disk but in no file: NTFS metadata, restore points, folders without access.
    pub missing: u64,
    pub no_access: u64,
    pub seconds: f64,
    pub largest: Vec<Found>,
}

/// File ids are already well spread numbers; the default hasher would take most of the adding up.
#[derive(Default)]
struct IdHasher(u64);
impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {
        unreachable!("only u64 ids are hashed")
    }
    fn write_u64(&mut self, n: u64) {
        let n = n.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = n ^ (n >> 32);
    }
}

impl Tree {
    pub fn folder(&self, id: FolderId) -> &Folder {
        &self.folders[id as usize]
    }

    pub fn root(&self) -> &Folder {
        self.folder(ROOT)
    }

    /// Everything used on the disk, seen in files or not.
    pub fn total(&self) -> u64 {
        self.root().disk + self.missing
    }

    /// The root first, `id` last.
    pub fn chain(&self, id: FolderId) -> Vec<FolderId> {
        let mut out = vec![id];
        while let Some(p) = self.folder(out[out.len() - 1]).parent() {
            out.push(p);
        }
        out.reverse();
        out
    }

    pub fn path(&self, id: FolderId) -> String {
        let mut out = String::new();
        for f in self.chain(id) {
            join(&mut out, &self.folder(f).name);
        }
        out
    }

    pub fn file_path(&self, folder: FolderId, index: u32) -> String {
        let mut out = self.path(folder);
        let f = self.folder(folder);
        join(&mut out, f.file_name(&f.files[index as usize]));
        out
    }

    /// `id` seen from `from`, one of the folders above it: empty when they are the same.
    pub fn path_from(&self, from: FolderId, id: FolderId) -> String {
        let mut out = String::new();
        for f in self.chain(id).into_iter().skip_while(|f| *f != from).skip(1) {
            join(&mut out, &self.folder(f).name);
        }
        out
    }

    /// Adds up from the bottom, counts a hard link only once and sorts from largest to smallest.
    /// A folder always comes after its parent in `folders`.
    pub fn add_up(&mut self) {
        let files = self.folders.iter().map(|f| f.files.len()).sum();
        let mut seen: HashSet<u64, BuildHasherDefault<IdHasher>> = HashSet::with_capacity_and_hasher(files, Default::default());
        let mut stack = vec![ROOT];
        while let Some(id) = stack.pop() {
            let f = &mut self.folders[id as usize];
            for file in &mut f.files {
                // Zero and all ones are how Windows says there is no id.
                file.repeated = !matches!(file.id, 0 | u64::MAX) && !seen.insert(file.id);
            }
            stack.extend(f.folders.iter().rev());
        }
        for i in (0..self.folders.len()).rev() {
            let mut f = std::mem::take(&mut self.folders[i]);
            (f.size, f.disk) = (0, 0);
            f.file_count = f.files.len() as u64;
            f.folder_count = f.folders.len() as u64;
            for file in &mut f.files {
                if file.repeated {
                    file.disk = 0;
                } else {
                    f.size += file.size;
                    f.disk += file.disk;
                }
            }
            for c in &f.folders {
                let c = self.folder(*c);
                f.size += c.size;
                f.disk += c.disk;
                f.file_count += c.file_count;
                f.folder_count += c.folder_count;
            }
            f.folders.sort_by_key(|c| std::cmp::Reverse(self.folder(*c).disk));
            f.files.sort_by_key(|file| std::cmp::Reverse(file.disk));
            self.folders[i] = f;
        }
    }

    /// The `n` files that take the most space inside `id`, subfolders included, largest first.
    pub fn largest_in(&self, id: FolderId, n: usize) -> Vec<Found> {
        use std::cmp::Reverse;
        let mut best = std::collections::BinaryHeap::with_capacity(n + 1);
        let mut stack = vec![id];
        while let Some(id) = stack.pop() {
            let f = self.folder(id);
            stack.extend(&f.folders);
            // Sorted already, so the first that does not fit ends this folder.
            for (i, file) in f.files.iter().enumerate() {
                if best.len() >= n && best.peek().is_none_or(|Reverse(least): &Reverse<Found>| file.disk <= least.disk) {
                    break;
                }
                best.push(Reverse(Found { disk: file.disk, folder: id, index: i as u32 }));
                if best.len() > n {
                    best.pop();
                }
            }
        }
        best.into_sorted_vec().into_iter().map(|Reverse(f)| f).collect()
    }
}

fn join(path: &mut String, name: &str) {
    if !path.is_empty() && !path.ends_with('\\') {
        path.push('\\');
    }
    path.push_str(name);
}

/// One thing directly inside a folder.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Item {
    Folder(FolderId),
    File(u32),
    /// The space used outside of any file, only in the root of a disk.
    Missing,
}

/// Folders, files and the missing space of `id` together, from largest to smallest.
pub fn items(tree: &Tree, id: FolderId, missing: u64) -> impl Iterator<Item = (Item, u64)> {
    let f = tree.folder(id);
    let (mut d, mut a, mut missing) = (0, 0, missing);
    std::iter::from_fn(move || {
        let folder = f.folders.get(d).map(|c| tree.folder(*c).disk);
        let file = f.files.get(a).map(|x| x.disk);
        if missing > 0 && missing > folder.unwrap_or(0).max(file.unwrap_or(0)) {
            return Some((Item::Missing, std::mem::take(&mut missing)));
        }
        match (folder, file) {
            (Some(x), y) if y.is_none_or(|y| x >= y) => {
                d += 1;
                Some((Item::Folder(f.folders[d - 1]), x))
            }
            (_, Some(y)) => {
                a += 1;
                Some((Item::File(a as u32 - 1), y))
            }
            _ if missing > 0 => Some((Item::Missing, std::mem::take(&mut missing))),
            _ => None,
        }
    })
}
