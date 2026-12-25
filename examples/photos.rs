//! Pictures of the interface with a made-up disk, without opening a window.
//!
//! cargo run --example photos -- <folder> [disk or folder to really scan]

#[path = "../tests/common/mod.rs"]
mod common;

use common::{Window, disk, window};
use egui::{pos2, vec2};
use raiox::i18n::Lang;
use raiox::scan::{Outcome, Scan};
use raiox::ui::Tab;
use std::path::Path;
use std::time::Instant;

fn shot(s: &mut Window, to: &Path, name: &str) {
    s.run_steps(3);
    let t = Instant::now();
    s.run_steps(10);
    let ms = t.elapsed().as_secs_f64() * 100.0;
    s.render().unwrap().save(to.join(format!("{name}.png"))).unwrap();
    println!("{name}: {ms:.1} ms of CPU a frame, {} blocks", s.state().map.blocks.len());
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let to = Path::new(&args[0]);
    std::fs::create_dir_all(to).unwrap();
    if let Some(root) = args.get(1) {
        let Outcome::Done(tree) = Scan::start(root, 12, || {}).wait() else { panic!("scan") };
        let mut s = window(Lang::Pt, 3440.0, 1400.0, true);
        let t = Instant::now();
        s.state_mut().show_tree(tree);
        s.step();
        println!("first frame after the scan: {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
        return shot(&mut s, to, "real");
    }
    let mut s = window(Lang::Pt, 1500.0, 900.0, true);
    shot(&mut s, to, "1-start");
    s.state_mut().show_tree(disk());
    s.step();
    s.hover_at(pos2(300.0, 420.0));
    shot(&mut s, to, "2-map");
    let videos = disk().folders.iter().position(|f| &*f.name == "Videos").unwrap() as u32;
    s.state_mut().map.go_to(videos);
    shot(&mut s, to, "3-inside");
    s.state_mut().toggle(1);
    s.state_mut().toggle(2);
    s.state_mut().tab = Tab::Folders;
    s.hover_at(s.state().rows_origin() + vec2(500.0, 150.0));
    shot(&mut s, to, "4-folders");
    s.state_mut().tab = Tab::Largest;
    shot(&mut s, to, "5-largest");
    for (name, lang, w, h) in [("6-tall", Lang::Pt, 1080.0, 1850.0), ("7-wide", Lang::Pt, 3440.0, 1390.0), ("8-least-english", Lang::En, 1000.0, 600.0)] {
        let mut s = window(lang, w, h, true);
        s.state_mut().show_tree(disk());
        shot(&mut s, to, name);
    }
}
