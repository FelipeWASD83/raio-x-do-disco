//! The window: choose a disk, read it, and look at what takes the space.

pub mod map;
pub mod table;

use crate::disks::{self, Disk, Kind};
use crate::fmt::{number, percent, size};
use crate::i18n::Lang;
use crate::scan::{Outcome, Scan};
use crate::theme;
use crate::tree::{FolderId, Found, Item, ROOT, Tree, items};
use crate::update::{self, Release};
use egui::{Align, Align2, Button, Color32, CursorIcon, Key, Layout, Modifiers, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use table::{Column, State, cell};

/// Measured on an NVMe disk: 4 is slower, more than 12 gains nothing.
const THREADS: usize = 12;
/// Shown of each folder in the list; the rest becomes one line with the sum.
const MOST_ROWS: usize = 1000;
const MOST_IN_FOLDER: usize = 1000;
/// Narrower than this, the list goes below the map.
const PORTRAIT: f32 = 1300.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Map,
    Folders,
    Largest,
}

/// A line of the list of folders.
struct Row {
    what: RowOf,
    depth: usize,
    disk: u64,
    /// Of the folder around it.
    share: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum RowOf {
    Folder(FolderId),
    File(FolderId, u32),
    Missing,
    Rest(usize),
}

enum Update {
    Quiet,
    Asking,
    Newest,
    Available(Release),
    Downloading,
    Installed,
    Failed(update::Error, Option<Release>),
}

pub struct App {
    ctx: egui::Context,
    lang: Lang,
    admin: bool,
    disks: Vec<Disk>,
    chosen: String,
    combo_was_open: bool,
    scan: Option<Scan>,
    tree: Option<Arc<Tree>>,
    status: String,
    failed: bool,
    pub tab: Tab,
    pub map: map::Map,
    side: State,
    side_columns: Vec<Column>,
    side_of: Option<FolderId>,
    side_files: Arc<Vec<Found>>,
    side_cache: HashMap<FolderId, Arc<Vec<Found>>>,
    /// Where he left the divider, for the window wide and tall. `None`: follows the window.
    split: [Option<f32>; 2],
    folders: State,
    folder_columns: Vec<Column>,
    rows: Vec<Row>,
    open: HashSet<FolderId>,
    largest: State,
    largest_columns: Vec<Column>,
    update: Arc<Mutex<Update>>,
    notes_open: bool,
    body_at: egui::Pos2,
    first_frame: Option<Box<dyn FnOnce()>>,
    drawn: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, l: Lang, admin: bool) -> App {
        let (disk, plain) = (l.t("Em disco", "On disk"), l.t("Tamanho", "Size"));
        let mut app = App {
            ctx: ctx.clone(),
            lang: l,
            admin,
            disks: Vec::new(),
            chosen: String::new(),
            combo_was_open: false,
            scan: None,
            tree: None,
            status: l.t("Escolha um disco e clique em Escanear.", "Choose a disk and click Scan.").into(),
            failed: false,
            tab: Tab::Map,
            map: Default::default(),
            side: State::default(),
            side_columns: vec![
                table::number(disk, 92.0),
                table::number(plain, 92.0),
                table::name(l.t("Arquivo", "File"), 200.0, 3.0),
                table::name(l.t("Subpasta", "Subfolder"), 120.0, 2.0),
            ],
            side_of: None,
            side_files: Default::default(),
            side_cache: HashMap::new(),
            split: [None; 2],
            folders: State::default(),
            folder_columns: vec![
                table::name(l.t("Nome", "Name"), 400.0, 1.0),
                table::number(disk, 110.0),
                table::number(l.t("% da pasta", "% of folder"), 100.0),
                table::number(plain, 110.0),
                table::number(l.t("Arquivos", "Files"), 110.0),
            ],
            rows: Vec::new(),
            open: HashSet::new(),
            largest: State::default(),
            largest_columns: vec![
                table::number(disk, 110.0),
                table::number(plain, 110.0),
                table::name(l.t("Arquivo", "File"), 300.0, 2.0),
                table::name(l.t("Pasta", "Folder"), 300.0, 3.0),
            ],
            update: Arc::new(Mutex::new(Update::Quiet)),
            notes_open: false,
            body_at: Default::default(),
            first_frame: None,
            drawn: false,
        };
        app.load_disks();
        app
    }

    /// Runs `f` once one whole frame has been drawn, which is the proof that the window works.
    pub fn on_first_frame(&mut self, f: impl FnOnce() + 'static) {
        self.first_frame = Some(Box::new(f));
    }

    // ---------- disks and scanning ----------

    fn load_disks(&mut self) {
        self.disks = disks::list();
        if self.disk().is_none() {
            let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()) + "\\";
            let first = self.disks.iter().find(|d| d.root == system).or(self.disks.first());
            self.chosen = first.map(|d| d.root.clone()).unwrap_or_default();
        }
    }

    fn disk(&self) -> Option<&Disk> {
        self.disks.iter().find(|d| d.root == self.chosen)
    }

    /// Replaces the disks of this computer (pictures of the interface).
    pub fn set_disks(&mut self, disks: Vec<Disk>) {
        self.chosen = disks[0].root.clone();
        self.disks = disks;
    }

    /// `C:` or `C:\`, when it is one of the disks.
    pub fn scan_root(&mut self, root: &str) {
        let root = root.trim_end_matches('\\').to_uppercase() + "\\";
        if self.disks.iter().any(|d| d.root == root) {
            self.chosen = root;
            self.start_scan();
        }
    }

    fn start_scan(&mut self) {
        if self.scan.is_some() || self.chosen.is_empty() {
            return;
        }
        self.clear();
        self.failed = false;
        let ctx = self.ctx.clone();
        self.scan = Some(Scan::start(&self.chosen, THREADS, move || ctx.request_repaint()));
    }

    fn clear(&mut self) {
        if let Some(tree) = self.tree.take() {
            // Hundreds of thousands of folders take a while to give back.
            std::thread::spawn(move || drop(tree));
        }
        self.map = Default::default();
        self.side_of = None;
        self.side_files = Default::default();
        self.side_cache.clear();
        self.rows.clear();
        self.open.clear();
        (self.side, self.folders, self.largest) = Default::default();
    }

    fn follow_scan(&mut self) {
        let Some(scan) = &self.scan else { return };
        let Some(outcome) = scan.take_outcome() else {
            self.ctx.request_repaint_after(Duration::from_millis(100));
            return;
        };
        self.scan = None;
        let l = self.lang;
        match outcome {
            Outcome::Done(tree) => self.show_tree(tree),
            Outcome::Stopped => self.status = l.t("Leitura interrompida.", "Scan stopped.").into(),
            Outcome::Failed(e) => {
                self.failed = true;
                self.status = format!("{} {e}", l.t("A leitura deu erro:", "The scan failed:"));
            }
        }
    }

    /// Shows a finished scan.
    pub fn show_tree(&mut self, tree: Arc<Tree>) {
        let l = self.lang;
        let r = tree.root();
        self.status = format!(
            "{} {} s:  {} {} {} {},  {} {}",
            l.t("Pronto em", "Done in"),
            if l == Lang::Pt { format!("{:.1}", tree.seconds).replace('.', ",") } else { format!("{:.1}", tree.seconds) },
            number(r.file_count, l),
            if r.file_count == 1 { l.t("arquivo em", "file in") } else { l.t("arquivos em", "files in") },
            number(r.folder_count, l),
            if r.folder_count == 1 { l.t("pasta", "folder") } else { l.t("pastas", "folders") },
            size(r.disk, l),
            l.t("em disco.", "on disk."),
        );
        if tree.no_access > 0 {
            self.status += &format!(
                "  {} {}",
                number(tree.no_access, l),
                if tree.no_access == 1 { l.t("pasta sem acesso", "folder without access") } else { l.t("pastas sem acesso", "folders without access") }
            );
            self.status += if self.admin {
                "."
            } else {
                l.t(" (reabra como administrador para ler essas também).", " (reopen as administrator to read those too).")
            };
        }
        if self.scan.is_none() && !self.disks.is_empty() {
            self.load_disks();
        }
        self.open.insert(ROOT);
        self.rows = rows_of(&tree, &self.open);
        self.tree = Some(tree);
        self.tab = Tab::Map;
        self.pick((ROOT, None));
    }

    /// The list next to the map shows what is inside the folder picked there.
    fn pick(&mut self, (folder, file): map::Picked) {
        let Some(tree) = &self.tree else { return };
        if self.side_of != Some(folder) {
            self.side_of = Some(folder);
            let found = self.side_cache.entry(folder).or_insert_with(|| Arc::new(tree.largest_in(folder, MOST_IN_FOLDER)));
            self.side_files = found.clone();
        }
        let row = file.and_then(|i| self.side_files.iter().position(|f| f.folder == folder && f.index == i));
        self.side.select(row);
    }

    /// Opens or closes a folder of the list.
    pub fn toggle(&mut self, id: FolderId) {
        let Some(tree) = &self.tree else { return };
        if has_inside(tree, id) {
            if !self.open.remove(&id) {
                self.open.insert(id);
            }
            self.rows = rows_of(tree, &self.open);
        }
    }

    // What the tests of the window look at.

    pub fn map_origin(&self) -> egui::Pos2 {
        self.map.origin
    }

    pub fn rows_origin(&self) -> egui::Pos2 {
        self.body_at
    }

    /// The folder shown in the list next to the map.
    pub fn listed(&self) -> Option<FolderId> {
        self.side_of
    }

    pub fn listed_row(&self) -> Option<usize> {
        self.side.selected
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    // ---------- update ----------

    /// `asked`: the button was pressed, so the answer is fresh and a failure is told.
    pub fn look_for_update(&mut self, asked: bool) {
        *self.update.lock().unwrap() = if asked { Update::Asking } else { Update::Quiet };
        let (state, ctx) = (self.update.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let answer = match update::check(asked) {
                Ok(Some(r)) => Update::Available(r),
                Ok(None) => Update::Newest,
                Err(e) if asked => Update::Failed(e, None),
                Err(_) => Update::Quiet,
            };
            let mut state = state.lock().unwrap();
            // The check of the start may answer late, with an update already on its way.
            if matches!(*state, Update::Quiet | Update::Asking) {
                *state = answer;
            }
            ctx.request_repaint();
        });
    }

    /// The window closes when the update is ready, so nothing that takes time may start.
    fn updating(&self) -> bool {
        matches!(*self.update.lock().unwrap(), Update::Downloading | Update::Installed)
    }

    fn install_update(&mut self, release: Release) {
        *self.update.lock().unwrap() = Update::Downloading;
        let (state, ctx) = (self.update.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let answer = match update::install(&release) {
                Ok(()) => Update::Installed,
                Err(e) => Update::Failed(e, Some(release)),
            };
            *state.lock().unwrap() = answer;
            ctx.request_repaint();
        });
    }

    // ---------- the window ----------

    pub fn frame(&mut self, ui: &mut Ui) {
        if !self.drawn {
            self.drawn = true;
            ui.request_repaint();
        } else if let Some(f) = self.first_frame.take() {
            f();
        }
        self.follow_scan();
        if matches!(*self.update.lock().unwrap(), Update::Installed) {
            ui.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let frame = egui::Frame::new().fill(theme::PAPER).inner_margin(egui::Margin { left: 14, right: 14, top: 12, bottom: 8 });
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            self.top(ui);
            ui.add_space(2.0);
            self.progress(ui);
            ui.add_space(4.0);
            self.tabs(ui);
            let all = ui.available_rect_before_wrap();
            let foot = 34.0;
            let body = Rect::from_min_max(all.min, pos2(all.right(), all.bottom() - foot));
            let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt("body"));
            self.body_at = body.min;
            self.body(&mut inside);
            let foot = Rect::from_min_max(pos2(all.left(), body.bottom() + 6.0), all.max);
            let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(foot).id_salt("foot").layout(Layout::left_to_right(Align::Center)));
            self.foot(&mut inside);
        });
        self.notes(ui);
    }

    fn top(&mut self, ui: &mut Ui) {
        let l = self.lang;
        let reading = self.scan.is_some();
        ui.horizontal(|ui| {
            let title = ui.label(RichText::new(l.t("Disco", "Disk")).font(theme::bold(15.0))).id;
            let line = |d: &Disk| {
                let kind = match d.kind {
                    Kind::Removable => l.t("Removível", "Removable"),
                    Kind::Local => "Local",
                    Kind::Network => l.t("Rede", "Network"),
                    Kind::Ram => "RAM",
                };
                let name = if d.name.is_empty() { kind } else { &d.name };
                let (used, total, free) = (size(d.used(), l), size(d.total, l), size(d.free, l));
                let of = l.t("usados de", "used of");
                format!("{}   {name}   ·   {used} {of} {total}   ·   {free} {}   ({kind}, {})", d.root, l.t("livres", "free"), d.file_system)
            };
            let shown = self.disk().map(line).unwrap_or_default();
            let mut chosen = None;
            let open = ui.add_enabled_ui(!reading, |ui| {
                let out = egui::ComboBox::from_id_salt("disk").width(560.0).truncate().selected_text(shown).show_ui(ui, |ui| {
                    ui.set_min_width(560.0);
                    for d in &self.disks {
                        if ui.selectable_label(d.root == self.chosen, line(d)).clicked() {
                            chosen = Some(d.root.clone());
                        }
                    }
                });
                out.response.labelled_by(title);
                out.inner.is_some()
            });
            if let Some(root) = chosen {
                self.chosen = root;
            }
            // A memory stick may have been put in or taken out meanwhile.
            if open.inner && !self.combo_was_open {
                self.load_disks();
            }
            self.combo_was_open = open.inner;

            let scan = Button::new(RichText::new(l.t("Escanear", "Scan")).font(theme::bold(14.0)).color(if reading { theme::MUTED } else { theme::WHITE }));
            let scan = if reading { scan } else { scan.fill(theme::BLUE).stroke(Stroke::new(1.0, theme::BLUE_DARK)) };
            if ui.add_enabled(!reading && !self.updating() && self.disk().is_some(), scan).clicked() {
                self.start_scan();
            }
            let can_stop = self.scan.as_ref().is_some_and(|s| !s.stopping());
            if ui.add_enabled(can_stop, Button::new(l.t("Parar", "Stop"))).clicked() && let Some(s) = &self.scan {
                s.stop();
            }
        });
        ui.horizontal(|ui| {
            let text = match self.disk() {
                None => l.t("Nenhum disco encontrado.", "No disk found.").to_owned(),
                Some(d) => {
                    let share = percent(d.used() as f64 / d.total.max(1) as f64, l);
                    let name = if d.name.is_empty() { String::new() } else { format!("  {}", d.name) };
                    format!(
                        "{}{name}:  {} {},  {} {} ({share}),  {} {}",
                        d.root,
                        size(d.total, l),
                        l.t("no total", "in total"),
                        size(d.used(), l),
                        l.t("usados", "used"),
                        size(d.free, l),
                        l.t("livres", "free")
                    )
                }
            };
            ui.label(text);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.admin {
                    let text = l.t("Administrador: lê até as pastas protegidas", "Administrator: reads even the protected folders");
                    ui.label(RichText::new(text).color(theme::MUTED));
                } else if ui.add_enabled(!self.updating(), Button::new(l.t("Reabrir como administrador", "Reopen as administrator"))).clicked() {
                    if disks::reopen_as_admin(self.disk().map(|d| d.root.as_str())) {
                        ui.send_viewport_cmd(egui::ViewportCommand::Close);
                    } else {
                        self.status = l
                            .t(
                                "Não abriu como administrador (o Windows pediu permissão e ela foi negada).",
                                "It did not open as administrator (Windows asked for permission and it was denied).",
                            )
                            .into();
                    }
                }
            });
        });
        let used = self.disk().map_or(0.0, |d| d.used() as f64 / d.total.max(1) as f64);
        bar(ui, 12.0, used, if used > 0.9 { theme::RED } else { theme::BLUE });
    }

    fn progress(&mut self, ui: &mut Ui) {
        let l = self.lang;
        let Some(scan) = &self.scan else {
            bar(ui, 4.0, if self.tree.is_some() { 1.0 } else { 0.0 }, theme::LEVELS[1]);
            let text = RichText::new(&self.status);
            ui.label(if self.failed { text.color(theme::RED) } else { text });
            return;
        };
        let p = scan.progress();
        let done = if p.used > 0 { (p.disk as f64 / p.used as f64).min(0.99) } else { 0.0 };
        bar(ui, 4.0, done, theme::LEVELS[1]);
        let text = if scan.stopping() {
            l.t("Parando...", "Stopping...").to_owned()
        } else {
            format!(
                "{} {}   {} {} {} {}   ·   {} {} {}   ·   {:.0} s",
                l.t("Lendo", "Reading"),
                scan.root,
                number(p.files, l),
                l.t("arquivos em", "files in"),
                number(p.folders, l),
                l.t("pastas", "folders"),
                size(p.disk, l),
                l.t("de", "of"),
                size(p.used, l),
                p.seconds
            )
        };
        ui.label(text);
        ui.add(egui::Label::new(RichText::new(p.current).color(theme::MUTED)).truncate());
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let l = self.lang;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (tab, text) in [
                (Tab::Map, l.t("Mapa", "Map")),
                (Tab::Folders, l.t("Pastas", "Folders")),
                (Tab::Largest, l.t("Maiores arquivos", "Largest files")),
            ] {
                let on = self.tab == tab;
                let text = RichText::new(text).font(if on { theme::bold(14.5) } else { theme::text(14.5) });
                let r = ui.add(Button::new(text.color(if on { theme::INK } else { theme::MUTED })).frame_when_inactive(false).min_size(vec2(0.0, 32.0)));
                if on {
                    let under = Rect::from_min_max(pos2(r.rect.left() + 10.0, r.rect.bottom() - 3.0), pos2(r.rect.right() - 10.0, r.rect.bottom()));
                    ui.painter().rect_filled(under, 1.5, theme::BLUE);
                }
                if r.clicked() {
                    self.tab = tab;
                }
            }
        });
    }

    fn body(&mut self, ui: &mut Ui) {
        let l = self.lang;
        let Some(tree) = self.tree.clone() else {
            let area = ui.available_rect_before_wrap();
            ui.painter().rect(area, 5.0, theme::WHITE, Stroke::new(1.0, theme::LINE), egui::StrokeKind::Inside);
            let text = if self.scan.is_some() {
                l.t("O mapa aparece aqui quando a leitura terminar.", "The map shows here when the scan ends.")
            } else {
                l.t("Escaneie um disco para ver o que ocupa espaço nele.", "Scan a disk to see what takes its space.")
            };
            ui.painter().text(area.center(), Align2::CENTER_CENTER, text, theme::text(15.0), theme::MUTED);
            return;
        };
        match self.tab {
            Tab::Map => self.map_tab(ui, &tree),
            Tab::Folders => self.folders_tab(ui, &tree),
            Tab::Largest => {
                let show = |ui: &Ui, row: usize, column: usize, rect: Rect| {
                    let found = tree.largest[row];
                    let f = &tree.folder(found.folder).files[found.index as usize];
                    let (text, color) = match column {
                        0 => (size(f.disk, l), theme::INK),
                        1 => (size(f.size, l), theme::MUTED),
                        2 => (tree.folder(found.folder).file_name(f).to_owned(), theme::INK),
                        _ => (tree.path(found.folder), theme::MUTED),
                    };
                    let cut = cell(ui, rect, &text, color, column < 2);
                    (text, cut)
                };
                table::show(ui, "largest", &mut self.largest_columns, tree.largest.len(), &mut self.largest, show);
            }
        }
    }

    // ---------- map ----------

    fn map_tab(&mut self, ui: &mut Ui, tree: &Tree) {
        const GAP: f32 = 12.0;
        let all = ui.available_rect_before_wrap();
        let tall = all.width() < PORTRAIT;
        let (length, least) = if tall { (all.height(), 140.0) } else { (all.width(), 300.0) };
        let normal = if tall { length * 0.38 } else { (length * 0.36).min(760.0) };
        let side = self.split[tall as usize].unwrap_or(normal).clamp(least, (length - 300.0).max(least));
        let (map, gap, list) = if tall {
            let y = all.bottom() - side;
            (all.with_max_y(y - GAP), Rect::from_x_y_ranges(all.x_range(), y - GAP..=y), all.with_min_y(y))
        } else {
            let x = all.right() - side;
            (all.with_max_x(x - GAP), Rect::from_x_y_ranges(x - GAP..=x, all.y_range()), all.with_min_x(x))
        };
        let cursor = if tall { CursorIcon::ResizeVertical } else { CursorIcon::ResizeHorizontal };
        let grip = ui.interact(gap, ui.scope_id().with("divider"), Sense::click_and_drag()).on_hover_and_drag_cursor(cursor);
        if let (true, Some(p)) = (grip.dragged(), grip.interact_pointer_pos()) {
            self.split[tall as usize] = Some(if tall { all.bottom() - p.y } else { all.right() - p.x } - GAP / 2.0);
        }
        if grip.double_clicked() {
            self.split[tall as usize] = None;
        }
        let mark = if tall { vec2(46.0, 4.0) } else { vec2(4.0, 46.0) };
        let hot = grip.hovered() || grip.dragged();
        ui.painter().rect_filled(Rect::from_center_size(gap.center(), mark), 2.0, if hot { theme::BLUE } else { theme::SMALLER_LINE });

        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace)) {
            self.map.up(tree);
        }
        let l = self.lang;
        let mut left = ui.new_child(egui::UiBuilder::new().max_rect(map).id_salt("map"));
        self.map.trail(&mut left, tree, l);
        let info = 24.0;
        let area = Rect::from_min_max(pos2(map.left(), left.cursor().top()), pos2(map.right(), map.bottom() - info));
        let mut inside = left.new_child(egui::UiBuilder::new().max_rect(area).id_salt("blocks"));
        let news = self.map.show(&mut inside, tree, l);
        if let Some(p) = ui.input(|i| i.pointer.hover_pos()).filter(|p| area.contains(*p) && inside.rect_contains_pointer(area))
            && let Some(b) = self.map.block_at((p.x - area.left()) as f64, (p.y - area.top()) as f64)
        {
            let line = Rect::from_min_max(pos2(map.left() - 6.0, area.bottom()), map.max);
            cell(ui, line, &self.map.describe(tree, b, l), theme::MUTED, false);
        }
        if let Some(p) = news {
            self.pick(p);
        }

        let mut right = ui.new_child(egui::UiBuilder::new().max_rect(list).id_salt("side"));
        self.side_list(&mut right, tree);
    }

    fn side_list(&mut self, ui: &mut Ui, tree: &Tree) {
        let l = self.lang;
        let Some(id) = self.side_of else { return };
        let folder = tree.folder(id);
        let title = RichText::new(format!("{}   ·   {}", folder.name, size(folder.disk, l))).font(theme::bold(15.0));
        ui.add(egui::Label::new(title).truncate());
        let mut text = format!(
            "{} {}",
            number(folder.file_count, l),
            if folder.file_count == 1 {
                l.t("arquivo aqui dentro, contando as subpastas", "file in here, counting the subfolders")
            } else {
                l.t("arquivos aqui dentro, contando as subpastas", "files in here, counting the subfolders")
            }
        );
        if folder.file_count > MOST_IN_FOLDER as u64 {
            text += &match l {
                Lang::Pt => format!("; mostrando os {} maiores", number(MOST_IN_FOLDER as u64, l)),
                Lang::En => format!("; showing the {} largest", number(MOST_IN_FOLDER as u64, l)),
            };
        }
        ui.add(egui::Label::new(RichText::new(text).color(theme::MUTED)).truncate());
        let files = self.side_files.clone();
        table::show(ui, "side", &mut self.side_columns, files.len(), &mut self.side, |ui, row, column, rect| {
            let found = files[row];
            let owner = tree.folder(found.folder);
            let f = &owner.files[found.index as usize];
            let ink = if f.repeated { theme::MUTED } else { theme::INK };
            let (text, color) = match column {
                0 => (size(f.disk, l), ink),
                1 => (size(f.size, l), theme::MUTED),
                2 if f.repeated => (format!("{}   ({})", owner.file_name(f), l.t("link físico, já contado", "hard link, already counted")), ink),
                2 => (owner.file_name(f).to_owned(), ink),
                _ => (tree.path_from(id, found.folder), theme::MUTED),
            };
            let cut = cell(ui, rect, &text, color, column < 2);
            (text, cut)
        });
    }

    // ---------- folders ----------

    fn folders_tab(&mut self, ui: &mut Ui, tree: &Tree) {
        const STEP: f32 = 18.0;
        const ARROW: f32 = 22.0;
        let l = self.lang;
        let mut toggle = None;
        if let Some(row) = self.folders.selected.and_then(|i| self.rows.get(i).map(|r| (i, r)))
            && ui.memory(|m| m.focused().is_none())
        {
            let folder = if let RowOf::Folder(f) = row.1.what { Some(f) } else { None };
            let open = folder.is_some_and(|f| self.open.contains(&f));
            let key = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
            if key(Key::ArrowRight) && !open {
                toggle = folder;
            }
            if key(Key::ArrowLeft) {
                if open {
                    toggle = folder;
                } else {
                    let up = self.rows[..row.0].iter().rposition(|r| r.depth < row.1.depth);
                    self.folders.select(up.or(Some(row.0)));
                }
            }
        }
        let (rows, open, admin) = (&self.rows, &self.open, self.admin);
        let clicked = table::show(ui, "folders", &mut self.folder_columns, rows.len(), &mut self.folders, |ui, row, column, rect| {
            let r = &rows[row];
            let folder = if let RowOf::Folder(f) = r.what { Some(tree.folder(f)) } else { None };
            if column > 0 {
                let text = match (column, r.what) {
                    (1, _) => size(r.disk, l),
                    (2, _) => percent(r.share, l),
                    (3, RowOf::Folder(_)) => folder.map(|f| size(f.size, l)).unwrap_or_default(),
                    (3, RowOf::File(f, i)) => size(tree.folder(f).files[i as usize].size, l),
                    (4, RowOf::Folder(_)) => folder.map(|f| number(f.file_count, l)).unwrap_or_default(),
                    _ => String::new(),
                };
                let cut = cell(ui, rect, &text, if column == 1 { theme::INK } else { theme::MUTED }, true);
                return (text, cut);
            }
            let (text, faded) = match r.what {
                RowOf::Folder(_) => {
                    let f = folder.unwrap();
                    if f.link {
                        (format!("{}   ({})", f.name, l.t("atalho para outra pasta, não somado aqui", "link to another folder, not counted here")), true)
                    } else if f.no_access {
                        (format!("{}   ({})", f.name, l.t("sem acesso", "no access")), true)
                    } else {
                        (f.name.to_string(), false)
                    }
                }
                RowOf::File(f, i) => {
                    let f = tree.folder(f);
                    let file = &f.files[i as usize];
                    let name = f.file_name(file);
                    if file.repeated {
                        let why = l.t("link físico: o mesmo arquivo já foi contado em outro lugar", "hard link: the same file was already counted somewhere else");
                        (format!("{name}   ({why})"), true)
                    } else {
                        (name.to_owned(), false)
                    }
                }
                RowOf::Missing if admin => (l.t("Fora dos arquivos listados: metadados do NTFS, pontos de restauração", "Outside of the listed files: NTFS metadata, restore points").into(), false),
                RowOf::Missing => (
                    l.t(
                        "Fora dos arquivos listados: metadados do NTFS, pontos de restauração, pastas sem acesso",
                        "Outside of the listed files: NTFS metadata, restore points, folders without access",
                    )
                    .into(),
                    false,
                ),
                RowOf::Rest(n) => (
                    match l {
                        Lang::Pt => format!("... mais {} itens menores", number(n as u64, l)),
                        Lang::En => format!("... {} more smaller items", number(n as u64, l)),
                    },
                    true,
                ),
            };
            let painter = ui.painter_at(rect);
            let left = rect.left() + 6.0 + r.depth as f32 * STEP;
            let middle = rect.center().y;
            if let RowOf::Folder(id) = r.what
                && has_inside(tree, id)
            {
                arrow(&painter, pos2(left + ARROW / 2.0 - 3.0, middle), open.contains(&id));
            }
            let icon = Rect::from_min_size(pos2(left + ARROW, middle - 8.0), vec2(16.0, 16.0));
            match r.what {
                RowOf::Folder(_) => folder_icon(&painter, icon),
                RowOf::File(..) => file_icon(&painter, icon),
                RowOf::Missing => missing_icon(&painter, icon),
                RowOf::Rest(_) => {}
            }
            let track = Rect::from_min_size(pos2(icon.right() + 8.0, middle - 3.0), vec2(64.0, 6.0));
            painter.rect_filled(track, 1.0, theme::TRACK);
            let color = if r.what == RowOf::Missing { theme::ORANGE } else if faded { theme::SMALLER_LINE } else { theme::BLUE };
            painter.rect_filled(track.with_max_x(track.left() + 64.0 * r.share.clamp(0.0, 1.0) as f32), 1.0, color);
            let ink = if r.what == RowOf::Missing { theme::ORANGE_INK } else if faded { theme::MUTED } else { theme::INK };
            let cut = cell(ui, rect.with_min_x(track.right()), &text, ink, false);
            (text, cut)
        });
        if let Some(c) = clicked
            && let RowOf::Folder(id) = self.rows[c.row].what
        {
            // The arrow answers to every click; the rest of the line, to the second one.
            let left = ui.max_rect().left() + 6.0 + self.rows[c.row].depth as f32 * STEP;
            if c.double || (left..left + ARROW).contains(&c.at.x) {
                toggle = Some(id);
            }
        }
        if let Some(id) = toggle {
            self.toggle(id);
            ui.request_repaint();
        }
    }

    // ---------- footer ----------

    fn foot(&mut self, ui: &mut Ui) {
        let l = self.lang;
        ui.label(RichText::new(format!("{} {}", l.t("Versão", "Version"), update::VERSION)).color(theme::MUTED));
        let state = self.update.clone();
        let state = state.lock().unwrap();
        let mut install = None;
        let text = match &*state {
            Update::Quiet => String::new(),
            Update::Asking => l.t("Procurando atualização...", "Looking for an update...").into(),
            Update::Newest => l.t("Você está na versão mais nova.", "This is the newest version.").into(),
            Update::Available(r) => format!("{} {}.", l.t("Saiu a versão", "There is a new version:"), r.version),
            Update::Downloading | Update::Installed => l.t("Baixando a versão nova...", "Downloading the new version...").into(),
            Update::Failed(e, _) => failure(*e, l).into(),
        };
        ui.label(RichText::new(text).color(theme::MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let busy = matches!(*state, Update::Asking | Update::Downloading | Update::Installed);
            let look = ui.add_enabled(!busy, Button::new(l.t("Procurar atualização", "Look for updates"))).clicked();
            if let Update::Available(r) | Update::Failed(_, Some(r)) = &*state {
                let button = Button::new(RichText::new(l.t("Atualizar agora", "Update now")).color(theme::WHITE)).fill(theme::BLUE);
                // Closing in the middle of a scan would throw it away.
                if ui.add_enabled(self.scan.is_none(), button).clicked() {
                    install = Some(r.clone());
                }
                if ui.button(l.t("O que mudou", "What is new")).clicked() {
                    self.notes_open = !self.notes_open;
                }
            }
            drop(state);
            if look {
                self.look_for_update(true);
            }
            if let Some(r) = install {
                self.install_update(r);
            }
        });
    }

    fn notes(&mut self, ui: &mut Ui) {
        let l = self.lang;
        let state = self.update.lock().unwrap();
        let (Update::Available(r) | Update::Failed(_, Some(r))) = &*state else { return };
        egui::Window::new(format!("{} {}", l.t("O que mudou na", "What is new in"), r.version))
            .open(&mut self.notes_open)
            .collapsible(false)
            .default_width(560.0)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ui.ctx(), |ui| {
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    for line in r.notes.lines() {
                        let bold = line.starts_with("**") || line.starts_with('#');
                        let text = RichText::new(line.trim_matches(['*', '#', ' ']).replace("- ", "·  "));
                        ui.label(if bold { text.font(theme::bold(14.0)) } else { text });
                    }
                });
            });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }
}

fn failure(e: update::Error, l: Lang) -> &'static str {
    use update::Error::*;
    match e {
        Offline => l.t("Sem conexão com o GitHub.", "GitHub cannot be reached."),
        NotFound => l.t("Ainda não tem versão publicada no GitHub.", "No version was published on GitHub yet."),
        Refused => l.t("O GitHub recusou a consulta. Tente daqui a pouco.", "GitHub refused the request. Try again in a while."),
        Broken => l.t("O pacote baixado não confere. Nada foi trocado.", "The downloaded package does not match. Nothing was replaced."),
        Development => l.t("Esta é a cópia de desenvolvimento: atualize com git pull.", "This is the development copy: update it with git pull."),
        CannotReplace => l.t("Não deu para trocar o programa nesta pasta. A versão atual continua valendo.", "The program in this folder could not be replaced. The current version stays."),
    }
}

fn has_inside(tree: &Tree, id: FolderId) -> bool {
    let f = tree.folder(id);
    !f.folders.is_empty() || !f.files.is_empty()
}

/// The lines of the list of folders, with what is inside each open one.
fn rows_of(tree: &Tree, open: &HashSet<FolderId>) -> Vec<Row> {
    fn inside(tree: &Tree, id: FolderId, depth: usize, open: &HashSet<FolderId>, out: &mut Vec<Row>) {
        if !open.contains(&id) {
            return;
        }
        let missing = if id == ROOT { tree.missing } else { 0 };
        let total = (tree.folder(id).disk + missing).max(1) as f64;
        let mut all = items(tree, id, missing);
        for (item, disk) in all.by_ref().take(MOST_ROWS) {
            let what = match item {
                Item::Folder(f) => RowOf::Folder(f),
                Item::File(i) => RowOf::File(id, i),
                Item::Missing => RowOf::Missing,
            };
            out.push(Row { what, depth, disk, share: disk as f64 / total });
            if let Item::Folder(f) = item {
                inside(tree, f, depth + 1, open, out);
            }
        }
        let (count, disk) = all.fold((0, 0), |(n, sum), (_, d)| (n + 1, sum + d));
        if count > 0 {
            out.push(Row { what: RowOf::Rest(count), depth, disk, share: disk as f64 / total });
        }
    }
    let mut out = vec![Row { what: RowOf::Folder(ROOT), depth: 0, disk: tree.total(), share: 1.0 }];
    inside(tree, ROOT, 1, open, &mut out);
    out
}

fn bar(ui: &mut Ui, height: f32, share: f64, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let round = height.min(6.0) / 2.0;
    ui.painter().rect_filled(r, round, theme::TRACK);
    if share > 0.0 {
        ui.painter().rect_filled(r.with_max_x(r.left() + (r.width() * share as f32).max(height)), round, color);
    }
}

fn arrow(p: &egui::Painter, c: egui::Pos2, open: bool) {
    let stroke = Stroke::new(1.6, theme::MUTED);
    let points = if open { [vec2(-4.0, -2.0), vec2(0.0, 2.0), vec2(4.0, -2.0)] } else { [vec2(-2.0, -4.0), vec2(2.0, 0.0), vec2(-2.0, 4.0)] };
    p.add(egui::Shape::line(points.map(|v| c + v).to_vec(), stroke));
}

fn folder_icon(p: &egui::Painter, r: Rect) {
    let at = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(r.min + vec2(x0, y0), r.min + vec2(x1, y1));
    p.rect_filled(at(1.0, 2.0, 7.5, 7.0), 1.5, Color32::from_rgb(0xD9, 0xA0, 0x33));
    p.rect_filled(at(1.0, 4.0, 15.0, 14.0), 1.5, Color32::from_rgb(0xD9, 0xA0, 0x33));
    p.rect_filled(at(1.0, 5.5, 15.0, 14.0), 1.5, Color32::from_rgb(0xF4, 0xC9, 0x5D));
}

fn file_icon(p: &egui::Painter, r: Rect) {
    let page = Rect::from_min_max(r.min + vec2(3.0, 1.0), r.min + vec2(13.0, 15.0));
    p.rect(page, 1.5, theme::WHITE, Stroke::new(1.0, theme::STEEL), egui::StrokeKind::Inside);
    for y in [5.0, 8.0, 11.0] {
        p.hline(page.left() + 2.5..=page.right() - 2.5, r.top() + y, Stroke::new(1.0, theme::SMALLER));
    }
}

fn missing_icon(p: &egui::Painter, r: Rect) {
    p.circle_filled(r.center(), 7.0, theme::ORANGE_DARK);
    p.text(r.center(), Align2::CENTER_CENTER, "!", theme::bold(11.0), theme::WHITE);
}
