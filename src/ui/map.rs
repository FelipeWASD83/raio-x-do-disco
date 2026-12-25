//! The map: each folder a block of the size of the space it takes, with what it has drawn inside.

use crate::fmt::{number, percent, size};
use crate::i18n::Lang;
use crate::theme;
use crate::tree::{FolderId, ROOT, Tree};
use crate::treemap::{self, Block, MARGIN, What};
use egui::{Color32, CursorIcon, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

const HEADER: f32 = 19.0;
const LINE: f32 = 16.0;

/// What is selected: a folder, or a file in it.
pub type Picked = (FolderId, Option<u32>);

#[derive(Default)]
pub struct Map {
    pub current: FolderId,
    pub picked: Option<Picked>,
    pub blocks: Vec<Block>,
    /// Where the map was last drawn.
    pub origin: egui::Pos2,
    built_for: Option<(FolderId, i32, i32)>,
}

fn rect(b: &Block, at: egui::Pos2) -> Rect {
    let r = b.rect;
    Rect::from_min_size(at + vec2(r.x as f32, r.y as f32), vec2(r.w as f32, r.h as f32))
}

impl Map {
    pub fn go_to(&mut self, folder: FolderId) {
        self.current = folder;
    }

    pub fn up(&mut self, tree: &Tree) {
        if let Some(p) = tree.folder(self.current).parent() {
            self.current = p;
        }
    }

    /// The deepest block under a point of the map.
    pub fn block_at(&self, x: f64, y: f64) -> Option<&Block> {
        self.blocks.iter().rev().find(|b| {
            let r = b.rect;
            x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h
        })
    }

    /// The way from the root to the current folder. Always one line high, whatever is in it.
    pub fn trail(&mut self, ui: &mut Ui, tree: &Tree, l: Lang) {
        let line = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 28.0));
        ui.advance_cursor_after_rect(line);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(line).layout(egui::Layout::left_to_right(egui::Align::Center)));
        ui.set_clip_rect(line.intersect(ui.clip_rect()));
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.spacing_mut().button_padding.x = 5.0;
        let mut chain = tree.chain(self.current);
        let label = |id: FolderId| -> String {
            let name = &tree.folder(id).name;
            if name.chars().count() > 40 { name.chars().take(39).chain(['…']).collect() } else { name.to_string() }
        };
        // Deep folders: the start and the end of the way are what matters.
        let room = line.width();
        let width = |ui: &Ui, ids: &[FolderId]| -> f32 {
            ids.iter().map(|id| ui.fonts_mut(|f| f.layout_no_wrap(label(*id), theme::bold(14.0), theme::INK)).size().x + 30.0).sum()
        };
        let mut skipped = false;
        while chain.len() > 3 && width(&ui, &chain) > room - 30.0 {
            chain.remove(1);
            skipped = true;
        }
        let last = chain.len() - 1;
        let mut go = None;
        for (i, id) in chain.iter().enumerate() {
            if i == last {
                ui.add_space(5.0);
                ui.label(RichText::new(label(*id)).font(theme::bold(14.0)));
                break;
            }
            if ui.add(egui::Button::new(RichText::new(label(*id)).color(theme::BLUE_DARK)).frame_when_inactive(false)).clicked() {
                go = Some(*id);
            }
            ui.label(RichText::new(if i == 0 && skipped { "›  …  ›" } else { "›" }).color(theme::MUTED));
        }
        if let Some(id) = go {
            self.go_to(id);
        }
        let hint = l.t("dois cliques entram na pasta   ·   Backspace volta", "double click enters a folder   ·   Backspace goes back");
        let g = ui.fonts_mut(|f| f.layout_no_wrap(hint.to_owned(), theme::text(12.5), theme::MUTED));
        if ui.available_width() > g.size().x + 20.0 {
            ui.painter().galley(pos2(line.right() - g.size().x - 2.0, line.center().y - g.size().y / 2.0), g, theme::MUTED);
        }
    }

    /// Returns the new selection, when there was a click.
    pub fn show(&mut self, ui: &mut Ui, tree: &Tree, l: Lang) -> Option<Picked> {
        let (area, response) = ui.allocate_exact_size(ui.available_size(), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, l.t("Mapa do disco", "Map of the disk")));
        self.origin = area.min;
        let key = (self.current, area.width() as i32, area.height() as i32);
        if self.built_for != Some(key) {
            let missing = if self.current == ROOT { tree.missing } else { 0 };
            self.blocks = treemap::build(tree, self.current, area.width() as f64, area.height() as f64, HEADER as f64, missing, treemap::MOST_BLOCKS);
            self.built_for = Some(key);
        }
        self.paint(ui, tree, area, l);

        let under = |p: egui::Pos2| self.block_at((p.x - area.left()) as f64, (p.y - area.top()) as f64);
        let painter = ui.painter_at(area);
        let mut news = None;
        let mut enter = None;
        if let Some(b) = response.hover_pos().and_then(under) {
            ui.set_cursor_icon(CursorIcon::PointingHand);
            painter.rect_stroke(rect(b, area.min), 0.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Inside);
            painter.rect_stroke(rect(b, area.min), 0.0, Stroke::new(1.0, theme::INK), StrokeKind::Outside);
            if response.clicked() {
                news = match b.what {
                    What::Folder(f) | What::Smaller(f, _) => Some((f, None)),
                    What::File(f, i) => Some((f, Some(i))),
                    What::Missing => None,
                };
            }
            if response.double_clicked() {
                enter = news.map(|(f, _)| f);
            }
        }
        if let Some(p) = news {
            self.picked = Some(p);
        }
        if let Some((folder, file)) = self.picked {
            let wanted = file.map_or(What::Folder(folder), |i| What::File(folder, i));
            if let Some(b) = self.blocks.iter().find(|b| b.what == wanted) {
                painter.rect_stroke(rect(b, area.min), 0.0, Stroke::new(3.0, theme::SELECTED), StrokeKind::Inside);
            }
        }
        if let Some(f) = enter {
            self.go_to(f);
            ui.request_repaint();
        }
        news
    }

    fn paint(&self, ui: &Ui, tree: &Tree, area: Rect, l: Lang) {
        let painter = ui.painter_at(area);
        let first = tree.chain(self.current).len() - 1;
        let color = |level: usize| theme::LEVELS[(first + level) % theme::LEVELS.len()];
        // Says if it was drawn. `whole`: a size cut in the middle would read as another number.
        let text = |r: Rect, text: String, font: FontId, color: Color32, centered: bool, whole: bool| {
            if r.width() < 26.0 || r.height() < LINE {
                return false;
            }
            let mut job = egui::text::LayoutJob::simple(text, font, color, f32::INFINITY);
            job.wrap.max_width = r.width() - 8.0;
            job.wrap.max_rows = if r.height() >= 2.0 * LINE + 6.0 && !centered { 2 } else { 1 };
            job.wrap.break_anywhere = true;
            let g = ui.fonts_mut(|f| f.layout_job(job));
            if whole && g.elided {
                return false;
            }
            let y = if centered { r.center().y - g.size().y / 2.0 } else { r.top() + 2.0 };
            painter.galley(pos2(r.left() + 4.0, y), g, color);
            true
        };
        for b in &self.blocks {
            let r = rect(b, area.min);
            if let What::Folder(id) = b.what {
                let c = color(b.level);
                painter.rect(r, 0.0, c, Stroke::new(1.0, theme::mix(c, Color32::BLACK, 0.35)), StrokeKind::Inside);
                let mut title = r;
                if b.open {
                    let m = MARGIN as f32;
                    // Lighter inside: shows where the folder ends even with little in it.
                    let inside = Rect::from_min_max(pos2(r.left() + m, r.top() + HEADER), r.max - vec2(m, m));
                    painter.rect_filled(inside, 0.0, theme::mix(c, Color32::WHITE, 0.55));
                    title.set_height(HEADER);
                }
                let name = &tree.folder(id).name;
                if !text(title, format!("{name}   {}", size(b.disk, l)), theme::bold(12.5), Color32::WHITE, true, true) {
                    text(title, name.to_string(), theme::bold(12.5), Color32::WHITE, true, false);
                }
                continue;
            }
            let base = color(b.level - 1);
            let (fill, line, name) = match b.what {
                What::File(f, i) => {
                    let f = tree.folder(f);
                    let name = f.file_name(&f.files[i as usize]).to_owned();
                    (theme::mix(base, Color32::WHITE, 0.78), theme::mix(base, Color32::WHITE, 0.4), name)
                }
                What::Smaller(_, n) => (theme::SMALLER, theme::SMALLER_LINE, smaller(n, l)),
                _ => (theme::ORANGE, theme::ORANGE_DARK, l.t("Fora dos arquivos (NTFS, sem acesso)", "Outside of files (NTFS, no access)").to_owned()),
            };
            painter.rect(r, 0.0, fill, Stroke::new(1.0, line), StrokeKind::Inside);
            if r.height() >= 2.0 * LINE + 6.0 {
                // The size gets its own line, so the name is cut to one.
                let top = Rect::from_min_size(r.min, vec2(r.width(), LINE + 2.0));
                text(top, name, theme::text(12.5), theme::INK, false, false);
                text(top.translate(vec2(0.0, LINE)), size(b.disk, l), theme::text(12.5), theme::INK, false, true);
            } else {
                text(r, name, theme::text(12.5), theme::INK, false, false);
            }
        }
    }

    pub fn describe(&self, tree: &Tree, b: &Block, l: Lang) -> String {
        let (place, what) = match b.what {
            What::Folder(f) => {
                let n = tree.folder(f).file_count;
                (tree.path(f), format!("{} {}", number(n, l), if n == 1 { l.t("arquivo", "file") } else { l.t("arquivos", "files") }))
            }
            What::File(f, i) => (tree.file_path(f, i), l.t("arquivo", "file").to_owned()),
            What::Smaller(f, n) => (tree.path(f), smaller(n, l) + l.t(", pequenos demais para desenhar", ", too small to draw")),
            What::Missing => (
                tree.path(ROOT),
                l.t(
                    "usado no disco fora de qualquer arquivo (metadados do NTFS, pontos de restauração, pastas sem acesso)",
                    "used on the disk outside of any file (NTFS metadata, restore points, folders without access)",
                )
                .to_owned(),
            ),
        };
        let share = percent(b.disk as f64 / tree.total().max(1) as f64, l);
        format!("{place}   ·   {}   ·   {share} {} {}   ·   {what}", size(b.disk, l), l.t("de", "of"), tree.root().name)
    }
}

fn smaller(n: u64, l: Lang) -> String {
    match (n, l) {
        (1, Lang::Pt) => "1 item menor".into(),
        (1, Lang::En) => "1 smaller item".into(),
        (_, Lang::Pt) => format!("{} itens menores", number(n, l)),
        (_, Lang::En) => format!("{} smaller items", number(n, l)),
    }
}
