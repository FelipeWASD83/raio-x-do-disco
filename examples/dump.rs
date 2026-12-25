//! Scans a disk or folder without a window and prints what it found: to measure, and to compare with
//! another program.
//!
//! cargo run --release --example dump -- <root> [threads] [levels of folders to list]

use raiox::scan::{Outcome, Scan};
use raiox::tree::{FolderId, ROOT, Tree};

fn list(tree: &Tree, id: FolderId, levels: usize) {
    let f = tree.folder(id);
    println!("{}\t{}\t{}\t{}\t{}", f.disk, f.size, f.file_count, f.folder_count, tree.path(id));
    if levels > 0 {
        f.folders.iter().for_each(|c| list(tree, *c, levels - 1));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize, or: usize| args.get(i).and_then(|a| a.parse().ok()).unwrap_or(or);
    if raiox::disks::is_admin() {
        raiox::disks::enable_backup_privilege();
    }
    match Scan::start(&args[0], number(1, 12), || {}).wait() {
        Outcome::Done(t) => {
            eprintln!("{:.2} s, {} without access, {} missing, {} folders", t.seconds, t.no_access, t.missing, t.folders.len());
            list(&t, ROOT, number(2, 0));
        }
        Outcome::Stopped => eprintln!("stopped"),
        Outcome::Failed(e) => eprintln!("failed: {e}"),
    }
}
