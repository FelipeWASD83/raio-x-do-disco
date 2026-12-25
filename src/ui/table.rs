//! A table of many rows of which only the visible ones are drawn. The columns are dragged by the
//! header, and the wide ones share what is left when the window grows.

use crate::theme;
use egui::{Align, Color32, CursorIcon, Key, Modifiers, Pos2, Rect, Response, Role, ScrollArea, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};

pub const ROW: f32 = 27.0;
const HEADER: f32 = 30.0;
const PAD: f32 = 8.0;
const LEAST: f32 = 50.0;

pub struct Column {
    pub title: &'static str,
    width: f32,
    /// Share of the space left; 0 keeps its width.
    grow: f32,
    right: bool,
}

pub fn number(title: &'static str, width: f32) -> Column {
    Column { title, width, grow: 0.0, right: true }
}

pub fn name(title: &'static str, width: f32, grow: f32) -> Column {
    Column { title, width, grow, right: false }
}

#[derive(Default)]
pub struct State {
    pub selected: Option<usize>,
    /// Brings the selected row into view in the next frame (or the top, when there is none).
    pub reveal: bool,
}

impl State {
    pub fn select(&mut self, row: Option<usize>) {
        self.selected = row;
        self.reveal = true;
    }

    /// Arrows, PageUp, PageDown, Home and End. `page` is how many rows fit.
    fn keys(&mut self, ui: &Ui, rows: usize, page: usize) {
        if rows == 0 || ui.memory(|m| m.focused().is_some()) || egui::Popup::is_any_open(ui.ctx()) {
            return;
        }
        let at = self.selected;
        let last = rows - 1;
        let moves: [(Key, usize); 6] = [
            (Key::ArrowDown, at.map_or(0, |i| (i + 1).min(last))),
            (Key::ArrowUp, at.map_or(0, |i| i.saturating_sub(1))),
            (Key::PageDown, (at.unwrap_or(0) + page).min(last)),
            (Key::PageUp, at.unwrap_or(0).saturating_sub(page)),
            (Key::Home, 0),
            (Key::End, last),
        ];
        for (key, to) in moves {
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                self.select(Some(to));
                return;
            }
        }
    }
}

/// Draws one line of text inside `rect`, cut with "…" when it does not fit; true when it was cut.
pub fn cell(ui: &Ui, rect: Rect, text: &str, color: Color32, right: bool) -> bool {
    let inner = rect.shrink2(vec2(PAD, 0.0));
    if inner.width() <= 4.0 || text.is_empty() {
        return false;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), theme::text(14.0), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(inner.width());
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let x = if right { inner.right() - galley.size().x } else { inner.left() };
    let elided = galley.elided;
    ui.painter().galley(pos2(x, inner.center().y - galley.size().y / 2.0), galley, color);
    elided
}

/// What a row got from the mouse.
pub struct Clicked {
    pub row: usize,
    pub double: bool,
    pub at: Pos2,
}

/// Shows the table in all the space left. `draw` paints one cell and returns its text and whether it
/// had to be cut, in which case all of it shows under the mouse.
pub fn show(
    ui: &mut Ui,
    id: &str,
    columns: &mut [Column],
    rows: usize,
    state: &mut State,
    mut draw: impl FnMut(&Ui, usize, usize, Rect) -> (String, bool),
) -> Option<Clicked> {
    let area = ui.available_rect_before_wrap();
    let bar = ui.spacing().scroll.allocated_width();
    ui.painter().rect(area, 5.0, theme::WHITE, Stroke::new(1.0, theme::LINE), egui::StrokeKind::Inside);
    let area = area.shrink(1.0);
    let room = (area.width() - bar).max(10.0);
    let widths = spread(columns, room);
    let edges: Vec<f32> = widths.iter().scan(area.left(), |x, w| Some(std::mem::replace(x, *x + w))).collect();

    let header = Rect::from_min_size(area.min, vec2(area.width(), HEADER));
    ui.painter().hline(header.x_range(), header.bottom(), Stroke::new(1.0, theme::LINE));
    for (i, c) in columns.iter().enumerate() {
        let r = Rect::from_min_size(pos2(edges[i], header.top()), vec2(widths[i], HEADER)).shrink2(vec2(PAD, 0.0));
        let mut job = egui::text::LayoutJob::simple_singleline(c.title.to_owned(), theme::bold(13.5), theme::MUTED);
        job.wrap = egui::text::TextWrapping::truncate_at_width(r.width().max(1.0));
        let g = ui.fonts_mut(|f| f.layout_job(job));
        let x = if c.right { r.right() - g.size().x } else { r.left() };
        ui.painter().galley(pos2(x, r.center().y - g.size().y / 2.0), g, theme::MUTED);
    }
    for i in 1..columns.len() {
        let x = edges[i];
        let grip = Rect::from_center_size(pos2(x, header.center().y), vec2(9.0, HEADER));
        let r = ui.interact(grip, ui.scope_id().with((id, "grip", i)), Sense::drag()).on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
        let hot = r.hovered() || r.dragged();
        ui.painter().vline(x, header.shrink2(vec2(0.0, if hot { 0.0 } else { 8.0 })).y_range(), Stroke::new(1.0, if hot { theme::BLUE } else { theme::LINE }));
        if r.dragged() {
            // Between what each one can give up.
            let by = r.drag_delta().x.clamp((LEAST - widths[i - 1]).min(0.0), (widths[i] - LEAST).max(0.0));
            columns[i - 1].width += by;
            columns[i].width -= by;
        }
    }

    let body = Rect::from_min_max(pos2(area.left(), header.bottom() + 1.0), area.max);
    state.keys(ui, rows, ((body.height() / ROW) as usize).saturating_sub(1).max(1));
    let mut clicked = None;
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(id));
    inside.set_clip_rect(body.intersect(ui.clip_rect()));
    inside.spacing_mut().item_spacing.y = 0.0;
    let mut scroll = ScrollArea::vertical().id_salt(id).auto_shrink(false).animated(false);
    if std::mem::take(&mut state.reveal) {
        // As little as needed: a row already in view does not move.
        let key = ui.scope_id().with((id, "offset"));
        let now: f32 = ui.data(|d| d.get_temp(key)).unwrap_or(0.0);
        let top = state.selected.unwrap_or(0) as f32 * ROW;
        let to = if state.selected.is_none() { 0.0 } else { now.min(top).max(top + ROW - body.height()) };
        scroll = scroll.vertical_scroll_offset(to.max(0.0));
    }
    let out = scroll.show_rows(&mut inside, ROW, rows, |ui, range| {
        for row in range {
            let (rect, r) = ui.allocate_exact_size(vec2(room, ROW), Sense::click());
            let fill = if state.selected == Some(row) {
                Some(theme::PICKED)
            } else if r.hovered() {
                Some(theme::HOVER)
            } else {
                (row % 2 == 1).then_some(theme::STRIPE)
            };
            if let Some(fill) = fill {
                ui.painter().rect_filled(rect, 0.0, fill);
            }
            let mut whole = None;
            let mut spoken = String::new();
            for (i, w) in widths.iter().enumerate() {
                let c = Rect::from_min_size(pos2(edges[i], rect.top()), vec2(*w, ROW));
                let (text, cut) = draw(ui, row, i, c);
                if !text.is_empty() {
                    spoken += if spoken.is_empty() { "" } else { ", " };
                    spoken += &text;
                }
                if cut && r.hover_pos().is_some_and(|p| c.contains(p)) {
                    whole = Some(text);
                }
            }
            let selected = state.selected == Some(row);
            r.widget_info(|| WidgetInfo::selected(Role::ListBoxOption, true, selected, &spoken));
            if r.clicked() {
                state.selected = Some(row);
                let at = r.interact_pointer_pos().unwrap_or(rect.min);
                clicked = Some(Clicked { row, double: r.double_clicked(), at });
            }
            if let Some(text) = whole {
                tip(r, &text);
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(ui.scope_id().with((id, "offset")), out.state.clamped_offset().y));
    ui.advance_cursor_after_rect(area);
    clicked
}

pub fn tip(r: Response, text: &str) {
    r.on_hover_ui_at_pointer(|ui| {
        ui.set_max_width(700.0);
        ui.with_layout(egui::Layout::top_down(Align::Min), |ui| ui.label(text));
    });
}

/// The width of each column in `room`: its own, plus its share of what is left or missing.
fn spread(columns: &[Column], room: f32) -> Vec<f32> {
    let spare = room - columns.iter().map(|c| c.width).sum::<f32>();
    let grow: f32 = columns.iter().map(|c| c.grow).sum();
    columns.iter().map(|c| (c.width + spare * c.grow / grow.max(0.01)).max(LEAST)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wide_columns_take_what_is_left() {
        let c = [number("a", 100.0), name("b", 200.0, 3.0), name("c", 100.0, 1.0)];
        assert_eq!(spread(&c, 800.0), [100.0, 500.0, 200.0]);
        assert_eq!(spread(&c, 400.0), [100.0, 200.0, 100.0]);
        assert_eq!(spread(&c, 100.0), [100.0, LEAST, LEAST]);
    }
}
