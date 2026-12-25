//! Colors, fonts and egui styling: a light, quiet window, so that the map is what has color.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, vec2};
use std::sync::Arc;

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const PAPER: Color32 = rgb(0xEE_F1_F5);
pub const WHITE: Color32 = Color32::WHITE;
pub const INK: Color32 = rgb(0x1D_27_33);
pub const MUTED: Color32 = rgb(0x5B_65_73);
pub const LINE: Color32 = rgb(0xD3_D9_E1);
pub const STEEL: Color32 = rgb(0x93_9D_AB);
pub const TRACK: Color32 = rgb(0xDC_E2_E9);
pub const STRIPE: Color32 = rgb(0xF7_F9_FB);
pub const BLUE: Color32 = rgb(0x2F_6F_D6);
pub const BLUE_DARK: Color32 = rgb(0x25_5B_B4);
pub const PICKED: Color32 = rgb(0xD6_E5_FB);
pub const HOVER: Color32 = rgb(0xEA_F1_FB);
pub const RED: Color32 = rgb(0xD6_45_45);
/// Space used outside of any file.
pub const ORANGE: Color32 = rgb(0xE0_9A_3A);
pub const ORANGE_DARK: Color32 = rgb(0xB7_73_1C);
pub const ORANGE_INK: Color32 = rgb(0x95_51_00);

/// Headers of the map by depth. A file takes the color of its folder, much lighter.
pub const LEVELS: [Color32; 6] = [rgb(0x35_66_9F), rgb(0x24_7B_70), rgb(0x68_78_24), rgb(0x9A_66_1F), rgb(0xA0_47_5D), rgb(0x67_54_A0)];
pub const SMALLER: Color32 = rgb(0xCF_D4_DB);
pub const SMALLER_LINE: Color32 = rgb(0xB4_BA_C3);
pub const SELECTED: Color32 = rgb(0xFF_7A_1A);

pub fn text(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// The fonts of Windows, mapped instead of read: the Chinese, Japanese and Korean ones are large and
/// most of each is never touched. File names come in every script.
fn fonts() -> FontDefinitions {
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into())).join("Fonts");
    let mut f = FontDefinitions::empty();
    let mut add = |file: &str| -> Option<String> {
        let map = unsafe { memmap2::Mmap::map(&std::fs::File::open(dir.join(file)).ok()?) }.ok()?;
        let bytes: &'static [u8] = Box::leak(Box::new(map));
        f.font_data.insert(file.to_owned(), Arc::new(FontData::from_static(bytes)));
        Some(file.to_owned())
    };
    let regular = add("segoeui.ttf");
    let strong = add("seguisb.ttf");
    let others: Vec<String> = ["seguisym.ttf", "YuGothR.ttc", "msgothic.ttc", "msyh.ttc", "malgun.ttf", "LeelawUI.ttf", "Nirmala.ttc", "ebrima.ttf", "mmrtext.ttf"].into_iter().filter_map(&mut add).collect();
    let family = |first: Option<String>, second: Option<String>| first.into_iter().chain(second).chain(others.clone()).collect::<Vec<_>>();
    let normal = family(regular.clone(), None);
    if normal.is_empty() {
        // A Windows without its own fonts: better the ones of egui than none.
        let mut f = FontDefinitions::default();
        let all = f.families[&FontFamily::Proportional].clone();
        f.families.insert(FontFamily::Name("bold".into()), all);
        return f;
    }
    f.families.insert(FontFamily::Proportional, normal.clone());
    f.families.insert(FontFamily::Monospace, normal);
    f.families.insert(FontFamily::Name("bold".into()), family(strong, regular));
    f
}

pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|s| {
        s.text_styles.insert(TextStyle::Body, text(14.0));
        s.text_styles.insert(TextStyle::Button, text(14.0));
        s.text_styles.insert(TextStyle::Small, text(12.5));
        s.text_styles.insert(TextStyle::Heading, bold(15.0));
        s.text_styles.insert(TextStyle::Monospace, text(14.0));
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(12.0, 5.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.scroll = egui::style::ScrollStyle { bar_width: 10.0, ..egui::style::ScrollStyle::solid() };
        s.interaction.selectable_labels = false;
        s.animation_time = 0.08;
        let v = &mut s.visuals;
        *v = egui::Visuals::light();
        v.override_text_color = Some(INK);
        v.panel_fill = PAPER;
        v.window_fill = WHITE;
        v.extreme_bg_color = TRACK;
        v.window_corner_radius = CornerRadius::same(8);
        v.window_stroke = Stroke::new(1.0, LINE);
        v.selection.bg_fill = PICKED;
        v.selection.stroke = Stroke::new(1.5, BLUE);
        v.hyperlink_color = BLUE;
        let w = &mut v.widgets;
        for (state, fill, line) in [
            (&mut w.noninteractive, WHITE, LINE),
            (&mut w.inactive, WHITE, LINE),
            (&mut w.hovered, HOVER, STEEL),
            (&mut w.active, PICKED, BLUE),
            (&mut w.open, WHITE, STEEL),
        ] {
            state.corner_radius = CornerRadius::same(5);
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, line);
            state.fg_stroke = Stroke::new(1.0, INK);
            state.expansion = 0.0;
        }
        w.inactive.bg_fill = STEEL; // The handle of the scroll bars.
        w.hovered.bg_fill = MUTED;
        w.active.bg_fill = MUTED;
    });
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}
