//! Reading a disk: every folder from a root down, several at a time.
//!
//! Each folder is read with GetFileInformationByHandleEx(FileIdBothDirectoryInfo), which tells for
//! everything in it, without opening file by file: size, space taken, attributes, reparse tag and id.
//! A file system that refuses it (some memory sticks) is read with the standard library instead.

use crate::disks;
use crate::tree::{Folder, FolderId, ROOT, Tree};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_INVALID_FUNCTION, ERROR_INVALID_LEVEL, ERROR_INVALID_PARAMETER,
    ERROR_NO_MORE_FILES, ERROR_NOT_SUPPORTED, HANDLE,
};
use windows::Win32::Storage::FileSystem::*;
use windows::core::PCWSTR;

const BUFFER: usize = 64 * 1024;
const LARGEST: usize = 500;
/// Junction and symbolic link: they lead somewhere already counted there. Any other reparse point,
/// such as the folders of OneDrive, is entered.
const NOT_FOLLOWED: [u32; 2] = [0xA000_0003, 0xA000_000C];

#[derive(Clone, Default, Debug)]
pub struct Progress {
    pub files: u64,
    pub folders: u64,
    pub disk: u64,
    /// Used on the disk when the scan started; 0 when unknown.
    pub used: u64,
    pub no_access: u64,
    pub seconds: f64,
    pub current: String,
}

pub enum Outcome {
    Done(Arc<Tree>),
    Stopped,
    Failed(String),
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    files: AtomicU64,
    folders: AtomicU64,
    disk: AtomicU64,
    no_access: AtomicU64,
    current: Mutex<String>,
    outcome: Mutex<Option<Outcome>>,
}

pub struct Scan {
    pub root: String,
    used: u64,
    started: Instant,
    shared: Arc<Shared>,
}

/// Folders still to read. `path` is what Windows uses, which may not be valid text.
struct Pending {
    id: FolderId,
    path: Vec<u16>,
}

struct Work {
    folders: Vec<Folder>,
    pending: Vec<Pending>,
    /// Read right now by some thread, which may still bring more.
    reading: usize,
}

struct Child {
    name: Vec<u16>,
    link: bool,
}

impl Scan {
    /// Starts reading in the background. `wake` is called once, when there is an outcome.
    pub fn start(root: &str, threads: usize, wake: impl FnOnce() + Send + 'static) -> Scan {
        let mut root = root.to_owned();
        if root.len() == 2 && root.ends_with(':') {
            root.push('\\'); // "C:" alone is the current folder of C:, not its root.
        }
        let space = disks::space(&root);
        let shared = Arc::new(Shared::default());
        let scan = Scan {
            used: space.map_or(0, |(total, free)| total - free),
            started: Instant::now(),
            shared: shared.clone(),
            root: root.clone(),
        };
        let (used, started) = (scan.used, scan.started);
        std::thread::spawn(move || {
            let outcome = match read_all(&root, threads.max(1), &shared) {
                Err(e) => Outcome::Failed(e),
                Ok(_) if shared.stop.load(Relaxed) => Outcome::Stopped,
                Ok(folders) => {
                    let mut tree = Tree { folders, no_access: shared.no_access.load(Relaxed), ..Default::default() };
                    tree.add_up();
                    if root.len() == 3 {
                        tree.missing = used.saturating_sub(tree.root().disk);
                    }
                    tree.largest = tree.largest_in(ROOT, LARGEST);
                    tree.seconds = started.elapsed().as_secs_f64();
                    Outcome::Done(Arc::new(tree))
                }
            };
            *shared.outcome.lock().unwrap() = Some(outcome);
            wake();
        });
        scan
    }

    pub fn stop(&self) {
        self.shared.stop.store(true, Relaxed);
    }

    pub fn stopping(&self) -> bool {
        self.shared.stop.load(Relaxed)
    }

    /// The outcome, once: `None` while reading.
    pub fn take_outcome(&self) -> Option<Outcome> {
        self.shared.outcome.lock().unwrap().take()
    }

    pub fn wait(&self) -> Outcome {
        loop {
            if let Some(o) = self.take_outcome() {
                return o;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn progress(&self) -> Progress {
        let s = &self.shared;
        Progress {
            files: s.files.load(Relaxed),
            folders: s.folders.load(Relaxed),
            disk: s.disk.load(Relaxed),
            used: self.used,
            no_access: s.no_access.load(Relaxed),
            seconds: self.started.elapsed().as_secs_f64(),
            current: s.current.lock().unwrap().clone(),
        }
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.stop();
    }
}

fn read_all(root: &str, threads: usize, shared: &Shared) -> Result<Vec<Folder>, String> {
    let mut path: Vec<u16> = r"\\?\".encode_utf16().collect();
    path.extend(root.encode_utf16());
    let work = Mutex::new(Work {
        folders: vec![Folder::new(root.into(), None, false)],
        pending: vec![Pending { id: ROOT, path }],
        reading: 0,
    });
    let more = Condvar::new();
    std::thread::scope(|s| {
        let started = (0..threads).filter(|_| {
            std::thread::Builder::new().spawn_scoped(s, || read_folders(&work, &more, shared)).is_ok()
        });
        if started.count() == 0 { Err("CreateThread".to_owned()) } else { Ok(()) }
    })?;
    Ok(work.into_inner().unwrap().folders)
}

fn read_folders(work: &Mutex<Work>, more: &Condvar, shared: &Shared) {
    let mut buffer = vec![0u64; BUFFER / 8];
    let mut count = 0u32;
    let mut w = work.lock().unwrap();
    loop {
        let Some(next) = w.pending.pop() else {
            if w.reading == 0 {
                more.notify_all();
                return;
            }
            w = more.wait(w).unwrap();
            continue;
        };
        if shared.stop.load(Relaxed) {
            w.pending.clear();
            continue;
        }
        w.reading += 1;
        drop(w);

        // Often enough for someone watching it.
        if count % 32 == 0 {
            *shared.current.lock().unwrap() = String::from_utf16_lossy(&next.path[4..]);
        }
        count = count.wrapping_add(1);
        let (read, children) = read_folder(&next.path, &mut buffer);
        shared.folders.fetch_add(1, Relaxed);
        shared.files.fetch_add(read.files.len() as u64, Relaxed);
        shared.disk.fetch_add(read.files.iter().map(|f| f.disk).sum(), Relaxed);
        shared.no_access.fetch_add(read.no_access as u64, Relaxed);
        let mut ready: Vec<(Folder, Option<Vec<u16>>)> = Vec::with_capacity(children.len());
        for c in children {
            let path = (!c.link).then(|| {
                let mut p = Vec::with_capacity(next.path.len() + 1 + c.name.len());
                p.extend_from_slice(&next.path);
                if p.last() != Some(&(b'\\' as u16)) {
                    p.push(b'\\' as u16);
                }
                p.extend_from_slice(&c.name);
                p
            });
            ready.push((Folder::new(String::from_utf16_lossy(&c.name).into(), Some(next.id), c.link), path));
        }

        w = work.lock().unwrap();
        w.reading -= 1;
        let first = w.folders.len() as FolderId;
        let this = &mut w.folders[next.id as usize];
        this.take_files(read);
        this.folders = (first..first + ready.len() as FolderId).collect();
        let before = w.pending.len();
        for (i, (folder, path)) in ready.into_iter().enumerate() {
            w.folders.push(folder);
            if let Some(path) = path {
                w.pending.push(Pending { id: first + i as FolderId, path });
            }
        }
        // One more is taken by this thread itself.
        if w.pending.len() - before > 1 {
            more.notify_all();
        }
    }
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn read_folder(path: &[u16], buffer: &mut [u64]) -> (Folder, Vec<Child>) {
    let mut out = Folder::default();
    let mut children = Vec::new();
    let wide: Vec<u16> = path.iter().copied().chain([0]).collect();
    let opened = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    };
    let Ok(folder) = opened.map(Handle) else {
        out.no_access = true;
        return (out, children);
    };
    let size = size_of_val(buffer);
    let mut first = true;
    loop {
        let got = unsafe { GetFileInformationByHandleEx(folder.0, FileIdBothDirectoryInfo, buffer.as_mut_ptr().cast(), size as u32) };
        if let Err(e) = got {
            let is = |w: windows::Win32::Foundation::WIN32_ERROR| e.code() == w.to_hresult();
            // An empty root of a FAT disk has not even the "." entry.
            if is(ERROR_NO_MORE_FILES) || (first && is(ERROR_FILE_NOT_FOUND)) {
                break;
            }
            let refused = [ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED, ERROR_INVALID_PARAMETER, ERROR_INVALID_LEVEL];
            if first && refused.into_iter().any(is) {
                return read_with_std(path);
            }
            out.no_access = true;
            break;
        }
        first = false;
        let bytes = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), size) };
        entries(bytes, &mut out, &mut children);
    }
    (out, children)
}

/// Walks the FILE_ID_BOTH_DIR_INFO entries of one answer of Windows.
fn entries(bytes: &[u8], out: &mut Folder, children: &mut Vec<Child>) {
    const NAME: usize = 104;
    let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let u64_at = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
    let mut at = 0;
    let mut name = Vec::new();
    let mut text = String::new();
    loop {
        let (size, disk) = (u64_at(at + 40), u64_at(at + 48));
        let attributes = u32_at(at + 56);
        let length = u32_at(at + 60) as usize;
        // For a reparse point this field, meant for the extended attributes, is its tag.
        let tag = u32_at(at + 64);
        name.clear();
        name.extend(bytes[at + NAME..at + NAME + length].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)));
        if attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0 {
            if !matches!(name.as_slice(), [0x2E] | [0x2E, 0x2E]) {
                children.push(Child { name: name.clone(), link: is_link(attributes, tag) });
            }
        } else {
            text.clear();
            text.extend(char::decode_utf16(name.iter().copied()).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
            out.add_file(&text, size, disk, u64_at(at + 96));
        }
        match u32_at(at) {
            0 => return,
            next => at += next as usize,
        }
    }
}

fn is_link(attributes: u32, tag: u32) -> bool {
    attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 && NOT_FOLLOWED.contains(&tag)
}

/// The way for file systems that do not answer the fast one: no space taken nor id, so the size
/// stands for both and hard links are not noticed.
fn read_with_std(path: &[u16]) -> (Folder, Vec<Child>) {
    let mut out = Folder::default();
    let mut children = Vec::new();
    let Ok(list) = std::fs::read_dir(std::ffi::OsString::from_wide(path)) else {
        out.no_access = true;
        return (out, children);
    };
    for e in list.flatten() {
        let Ok(m) = e.metadata() else { continue };
        if m.file_attributes() & FILE_ATTRIBUTE_DIRECTORY.0 != 0 {
            children.push(Child { name: e.file_name().encode_wide().collect(), link: m.file_type().is_symlink() });
        } else {
            out.add_file(&e.file_name().to_string_lossy(), m.file_size(), m.file_size(), 0);
        }
    }
    (out, children)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn names(read: &(Folder, Vec<Child>)) -> (Vec<(String, u64)>, Vec<(String, bool)>) {
        let mut files: Vec<_> = read.0.files.iter().map(|f| (read.0.file_name(f).to_owned(), f.size)).collect();
        let mut folders: Vec<_> = read.1.iter().map(|c| (String::from_utf16_lossy(&c.name), c.link)).collect();
        files.sort();
        folders.sort();
        (files, folders)
    }

    fn wide(p: &Path) -> Vec<u16> {
        r"\\?\".encode_utf16().chain(p.as_os_str().encode_wide()).collect()
    }

    #[test]
    fn both_ways_of_reading_agree() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        std::fs::write(p.join("três.txt"), vec![1; 12_345]).unwrap();
        std::fs::write(p.join("empty"), []).unwrap();
        std::fs::create_dir(p.join("acentuação e 日本")).unwrap();
        let junction = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(p.join("link")).arg(p.join("acentuação e 日本")).output().unwrap();
        assert!(junction.status.success());
        let fast = names(&read_folder(&wide(p), &mut vec![0; BUFFER / 8]));
        assert_eq!(fast, names(&read_with_std(&wide(p))));
        assert_eq!(fast.0, [("empty".into(), 0), ("três.txt".into(), 12_345)]);
        assert_eq!(fast.1, [("acentuação e 日本".into(), false), ("link".into(), true)]);
    }

    #[test]
    fn a_folder_larger_than_the_buffer_is_read_whole() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..300 {
            std::fs::write(dir.path().join(format!("{i:0>120}")), [0; 3]).unwrap();
        }
        // Each entry takes about 344 bytes: a dozen answers.
        let (read, _) = read_folder(&wide(dir.path()), &mut vec![0; 8 * 1024 / 8]);
        assert_eq!(read.files.len(), 300);
        assert!(!read.no_access);
    }

    #[test]
    fn a_folder_that_is_not_there_has_no_access() {
        let dir = tempfile::tempdir().unwrap();
        let gone = wide(&dir.path().join("gone"));
        assert!(read_folder(&gone, &mut vec![0; BUFFER / 8]).0.no_access);
        assert!(read_with_std(&gone).0.no_access);
    }
}
