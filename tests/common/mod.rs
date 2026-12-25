//! A made-up disk, for the tests of the window and for its pictures.

use egui_kittest::Harness;
use raiox::disks::{Disk, Kind};
use raiox::i18n::Lang;
use raiox::tree::{Folder, FolderId, ROOT, Tree};
use raiox::ui::App;
use std::sync::Arc;

const GB: f64 = (1u64 << 30) as f64;

fn folder(t: &mut Tree, parent: FolderId, name: &str) -> FolderId {
    t.folders.push(Folder::new(name.into(), Some(parent), false));
    let id = t.folders.len() as FolderId - 1;
    t.folders[parent as usize].folders.push(id);
    id
}

/// Files whose sizes fall from `largest`, in gigabytes.
fn files(t: &mut Tree, id: FolderId, name: &str, end: &str, count: usize, largest: f64) {
    for i in 0..count {
        let size = (largest * GB / (1.0 + i as f64 * 0.7)) as u64;
        t.folders[id as usize].add_file(&format!("{name}{:02}.{end}", i + 1), size, size.next_multiple_of(4096), 0);
    }
}

pub fn disk() -> Arc<Tree> {
    let mut t = Tree { folders: vec![Folder::new(r"C:\".into(), None, false)], ..Default::default() };
    let t_ = &mut t;
    let users = folder(t_, ROOT, "Users");
    let ana = folder(t_, users, "Ana");
    let videos = folder(t_, ana, "Videos");
    files(t_, videos, "viagem ", "mp4", 24, 38.0);
    let exports = folder(t_, videos, "Exportados");
    files(t_, exports, "corte final ", "mov", 9, 22.0);
    let photos = folder(t_, ana, "Pictures");
    for year in 2019..2027 {
        let y = folder(t_, photos, &year.to_string());
        files(t_, y, "IMG_", "raw", 30, 0.9);
    }
    let japanese = folder(t_, ana, "音楽 e trilhas");
    files(t_, japanese, "夜の街 ", "flac", 40, 0.6);
    let cache = folder(t_, ana, "AppData");
    for name in ["Browser", "Editor", "Discord", "Temp", "Packages"] {
        let c = folder(t_, cache, name);
        files(t_, c, "cache_", "bin", 25, 1.4);
    }
    let games = folder(t_, ROOT, "Games");
    for (name, size) in [("Starfield Express", 62.0), ("Rally Norte", 41.0), ("Castelo de Areia", 18.0), ("Pinball 98", 0.4)] {
        let g = folder(t_, games, name);
        files(t_, g, "data", "pak", 12, size / 3.0);
        let audio = folder(t_, g, "Audio");
        files(t_, audio, "bank_", "wem", 15, size / 30.0);
    }
    let programs = folder(t_, ROOT, "Program Files");
    for name in ["Photo Editor", "Video Suite", "Office Tools", "Runtime", "Drivers"] {
        let p = folder(t_, programs, name);
        files(t_, p, "lib", "dll", 30, 0.7);
    }
    let windows = folder(t_, ROOT, "Windows");
    let sxs = folder(t_, windows, "WinSxS");
    for i in 0..1200u64 {
        // The last ones are hard links to the first.
        t_.folders[sxs as usize].add_file(&format!("component_{i:04}.dll"), 9_000_000, 9_003_008, 1 + i % 1190);
    }
    let system = folder(t_, windows, "System32");
    files(t_, system, "sys", "dll", 200, 0.8);
    files(t_, ROOT, "pagefile", "sys", 1, 16.0);
    let volume = folder(t_, ROOT, "System Volume Information");
    t_.folders[volume as usize].no_access = true;
    t_.folders.push(Folder::new("Documents and Settings".into(), Some(ROOT), true));
    let link = t_.folders.len() as FolderId - 1;
    t_.folders[0].folders.push(link);
    t.add_up();
    t.missing = (31.0 * GB) as u64;
    t.no_access = 1;
    t.seconds = 8.4;
    t.largest = t.largest_in(ROOT, 500);
    Arc::new(t)
}

pub type Window = Harness<'static, App>;

pub fn window(lang: Lang, w: f32, h: f32, draw: bool) -> Window {
    let mut app = App::new(&egui::Context::default(), lang, false);
    let total = 1000 << 30;
    app.set_disks(vec![Disk { root: r"C:\".into(), name: "Sistema".into(), file_system: "NTFS".into(), kind: Kind::Local, total, free: 380 << 30 }]);
    let b = Harness::builder().with_size([w, h]).with_step_dt(1.0 / 60.0).with_context_setup(raiox::theme::install);
    let b = if draw { b.wgpu() } else { b };
    let mut s = b.build_ui_state(
        |ui, app: &mut App| {
            // The harness leaves a margin that the real window does not have.
            let all = ui.ctx().content_rect();
            let mut whole = ui.new_child(egui::UiBuilder::new().max_rect(all));
            whole.set_clip_rect(all);
            app.frame(&mut whole)
        },
        app,
    );
    s.run_steps(3);
    s
}
