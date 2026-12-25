//! The window without a window: clicks, double clicks and keys on a made-up disk.

mod common;

use common::{Window, disk, window};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2};
use egui_kittest::kittest::Queryable;
use raiox::i18n::Lang;
use raiox::tree::ROOT;
use raiox::treemap::What;
use raiox::ui::Tab;

fn opened(w: f32, h: f32) -> Window {
    let mut s = window(Lang::Pt, w, h, false);
    s.state_mut().show_tree(disk());
    s.run_steps(3);
    s
}

fn click(s: &mut Window, at: Pos2, times: usize) {
    s.hover_at(at);
    s.run_steps(2);
    for _ in 0..times {
        for pressed in [true, false] {
            s.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            s.run_steps(1);
        }
    }
    // Long enough for the next click not to be taken as the second of this one.
    s.run_steps(30);
}

/// Where on the screen a block of the map is: found by asking the map itself.
fn place(s: &Window, what: What) -> Pos2 {
    let app = s.state();
    let b = app.map.blocks.iter().find(|b| b.what == what).expect("on the map");
    app.map_origin() + egui::vec2((b.rect.x + b.rect.w / 2.0) as f32, b.rect.y as f32 + 8.0)
}

fn folder(name: &str) -> u32 {
    disk().folders.iter().position(|f| &*f.name == name).unwrap() as u32
}

#[test]
fn the_map_picks_enters_and_goes_back() {
    let mut s = opened(1500.0, 900.0);
    assert_eq!(s.state().tab, Tab::Map);
    assert_eq!(s.state().map.current, ROOT);
    let games = folder("Games");
    let at = place(&s, What::Folder(games));
    click(&mut s, at, 1);
    assert_eq!(s.state().map.picked, Some((games, None)));
    assert_eq!(s.state().map.current, ROOT);
    assert_eq!(s.state().listed(), Some(games));
    click(&mut s, at, 2);
    assert_eq!(s.state().map.current, games);
    assert_eq!(s.state().map.blocks[0].what, What::Folder(games));

    let deep = folder("Rally Norte");
    let at = place(&s, What::Folder(deep));
    click(&mut s, at, 2);
    assert_eq!(s.state().map.current, deep);
    s.get_by_label("Games").click();
    s.run_steps(3);
    assert_eq!(s.state().map.current, games);
    for _ in 0..3 {
        s.key_press(Key::Backspace);
        s.run_steps(2);
    }
    assert_eq!(s.state().map.current, ROOT);
}

#[test]
fn a_file_of_the_map_is_marked_in_the_list() {
    let mut s = opened(1500.0, 900.0);
    let videos = folder("Videos");
    let at = place(&s, What::File(videos, 0));
    click(&mut s, at, 1);
    assert_eq!(s.state().map.picked, Some((videos, Some(0))));
    assert_eq!(s.state().listed(), Some(videos));
    assert_eq!(s.state().listed_row(), Some(0));
}

#[test]
fn the_list_of_folders_opens_with_mouse_and_keys() {
    let mut s = opened(1500.0, 900.0);
    s.get_by_label("Pastas").click();
    s.run_steps(3);
    assert_eq!(s.state().tab, Tab::Folders);
    // The root, its 4 folders, the file, the missing space, the one without access and the link.
    let closed = s.state().row_count();
    assert_eq!(closed, 9);
    s.key_press(Key::ArrowDown);
    s.run_steps(2);
    s.key_press(Key::ArrowDown);
    s.run_steps(2);
    s.key_press(Key::ArrowRight);
    s.run_steps(2);
    let open = s.state().row_count();
    assert!(open > closed);
    s.key_press(Key::ArrowLeft);
    s.run_steps(2);
    assert_eq!(s.state().row_count(), closed);

    let row = s.state().rows_origin() + egui::vec2(300.0, table_row(1));
    click(&mut s, row, 1);
    assert_eq!(s.state().row_count(), closed);
    click(&mut s, row, 2);
    assert_eq!(s.state().row_count(), open);
    let arrow = s.state().rows_origin() + egui::vec2(6.0 + 18.0 + 8.0, table_row(1));
    click(&mut s, arrow, 1);
    assert_eq!(s.state().row_count(), closed);
}

fn table_row(i: usize) -> f32 {
    31.0 + (i as f32 + 0.5) * raiox::ui::table::ROW
}

#[test]
fn a_folder_with_too_many_files_ends_in_one_line() {
    let mut s = opened(1500.0, 900.0);
    s.state_mut().tab = Tab::Folders;
    let before = s.state().row_count();
    s.state_mut().toggle(folder("Windows"));
    s.state_mut().toggle(folder("WinSxS"));
    s.run_steps(2);
    // Two folders of Windows with nothing else, and 1000 files plus the line of the rest.
    assert_eq!(s.state().row_count(), before + 2 + 1001);
}

#[test]
fn every_size_and_language_draws() {
    for lang in [Lang::Pt, Lang::En] {
        for (w, h) in [(1000.0, 600.0), (1080.0, 1880.0), (3440.0, 1400.0)] {
            let mut s = window(lang, w, h, false);
            s.state_mut().show_tree(disk());
            for tab in [Tab::Map, Tab::Folders, Tab::Largest] {
                s.state_mut().tab = tab;
                s.run_steps(3);
                s.hover_at(pos2(w / 3.0, h / 2.0));
                s.run_steps(2);
            }
        }
    }
}
