//! Raio-X do Disco: reads a whole disk and shows what takes the space. It only reads: nothing here
//! deletes, moves or changes a file of the disk being looked at.

pub mod disks;
pub mod fmt;
pub mod i18n;
pub mod scan;
pub mod theme;
pub mod tree;
pub mod treemap;
pub mod ui;
pub mod update;

use i18n::Lang;

fn icon() -> egui::IconData {
    let png = image::load_from_memory(include_bytes!("../icon/icon.png")).expect("icon").into_rgba8();
    egui::IconData { width: png.width(), height: png.height(), rgba: png.into_raw() }
}

/// Opens the window. `scan` starts reading that drive at once; `ready` runs once the window has drawn.
pub fn run(lang: Lang, scan: Option<String>, ready: impl FnOnce() + 'static) -> bool {
    let admin = disks::is_admin();
    if admin {
        disks::enable_backup_privilege();
    }
    let name = lang.t("Raio-X do Disco", "Disk X-Ray");
    let mut title = format!("{name} {}", update::VERSION);
    if admin {
        title += lang.t("  (administrador)", "  (administrator)");
    }
    let window = egui::ViewportBuilder::default()
        .with_title(title)
        .with_app_id("RaioXDoDisco")
        .with_inner_size([1500.0, 900.0])
        .with_min_inner_size([1000.0, 600.0])
        .with_icon(icon());
    let options = eframe::NativeOptions { viewport: window, centered: true, ..Default::default() };
    eframe::run_native(
        "raio-x-do-disco",
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            let mut app = ui::App::new(&cc.egui_ctx, lang, admin);
            app.on_first_frame(ready);
            app.look_for_update(false);
            if let Some(root) = scan {
                app.scan_root(&root);
            }
            Ok(Box::new(app))
        }),
    )
    .is_ok()
}
