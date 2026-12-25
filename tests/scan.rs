//! Reading real folders: the sum, hard links counted once, junctions not entered, stopping.

use raiox::scan::{Outcome, Scan};
use raiox::tree::{ROOT, Tree};
use std::path::Path;
use std::sync::Arc;

const PLAIN: u64 = 10_000 + 50_000 + 123 + 777;

fn sample() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    std::fs::create_dir_all(p.join(r"a\b")).unwrap();
    std::fs::create_dir(p.join("empty")).unwrap();
    std::fs::create_dir(p.join("acentuação e 日本")).unwrap();
    std::fs::write(p.join(r"a\one.bin"), vec![1; 10_000]).unwrap();
    std::fs::write(p.join(r"a\b\two.bin"), vec![2; 50_000]).unwrap();
    std::fs::write(p.join("three.txt"), vec![3; 123]).unwrap();
    std::fs::write(p.join(r"acentuação e 日本\ç.bin"), vec![4; 777]).unwrap();
    dir
}

fn read(p: &Path) -> Arc<Tree> {
    match Scan::start(p.to_str().unwrap(), 4, || {}).wait() {
        Outcome::Done(t) => t,
        Outcome::Stopped => panic!("stopped"),
        Outcome::Failed(e) => panic!("{e}"),
    }
}

#[test]
fn adds_up_everything() {
    let dir = sample();
    let t = read(dir.path());
    let r = t.root();
    assert_eq!((r.size, r.file_count, r.folder_count), (PLAIN, 4, 4));
    // A tiny file may live inside the NTFS index and take no space of its own.
    assert!(r.disk >= 60_000);
    assert_eq!((t.missing, t.no_access), (0, 0));
}

#[test]
fn sorted_from_largest_to_smallest() {
    let dir = sample();
    let t = read(dir.path());
    let a = t.folder(t.root().folders[0]);
    assert_eq!((&*a.name, a.size), ("a", 60_000));
    assert_eq!(a.files.iter().map(|f| a.file_name(f)).collect::<Vec<_>>(), ["one.bin"]);
    let first = t.largest[0];
    assert!(t.file_path(first.folder, first.index).ends_with(r"\a\b\two.bin"));
    assert_eq!(t.path_from(ROOT, first.folder), r"a\b");
    assert_eq!(t.path_from(first.folder, first.folder), "");
    assert_eq!(t.largest_in(ROOT, 2), t.largest[..2]);
    let disks: Vec<u64> = t.largest.iter().map(|f| f.disk).collect();
    assert!(disks.is_sorted_by(|a, b| a >= b));
}

#[test]
fn a_hard_link_counts_once() {
    let dir = sample();
    std::fs::hard_link(dir.path().join(r"a\b\two.bin"), dir.path().join("two again.bin")).unwrap();
    let t = read(dir.path());
    assert_eq!((t.root().size, t.root().file_count), (PLAIN, 5));
    let repeated = t.folders.iter().flat_map(|f| &f.files).filter(|f| f.repeated).count();
    assert_eq!(repeated, 1);
}

#[test]
fn a_junction_is_not_entered() {
    let dir = sample();
    let p = dir.path();
    let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(p.join("shortcut")).arg(p.join("a")).output().unwrap();
    assert!(made.status.success());
    let t = read(p);
    let link = t.folders.iter().find(|f| &*f.name == "shortcut").unwrap();
    assert!(link.link && link.size == 0 && link.files.is_empty());
    assert_eq!(t.root().size, PLAIN);
}

#[test]
fn many_folders_with_many_threads() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..400 {
        let p = dir.path().join(format!(r"{}\{}\{i}", i % 7, i % 31));
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join("f"), vec![0; i]).unwrap();
    }
    for _ in 0..10 {
        let Outcome::Done(t) = Scan::start(dir.path().to_str().unwrap(), 32, || {}).wait() else { panic!() };
        assert_eq!((t.root().file_count, t.root().size), (400, (0..400).sum::<u64>()));
        assert_eq!(t.root().folder_count as usize, t.folders.len() - 1);
    }
}

#[test]
fn stops_when_told() {
    let scan = Scan::start("C:", 2, || {});
    assert_eq!(scan.root, r"C:\");
    scan.stop();
    assert!(matches!(scan.wait(), Outcome::Stopped));
}

#[test]
fn a_root_that_is_not_there() {
    let dir = tempfile::tempdir().unwrap();
    let t = read(&dir.path().join("gone"));
    assert!(t.root().no_access && t.no_access == 1);
}
