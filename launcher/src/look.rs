//! What everything looks like: the colors and letters of the game and its website.

use egui::{Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Stroke};
use std::sync::Arc;

pub const DARK: Color32 = Color32::from_rgb(0x0b, 0x0e, 0x11);
pub const WHITE: Color32 = Color32::from_rgb(0xf4, 0xf5, 0xf2);
/// Longer texts, and what matters less.
pub const TEXT: Color32 = Color32::from_rgb(0xd2, 0xd7, 0xd6);
pub const GRAY: Color32 = Color32::from_rgb(0x9a, 0xa4, 0xa6);
pub const PINE: Color32 = Color32::from_rgb(0x34, 0x78, 0x50);
pub const LIGHT_PINE: Color32 = Color32::from_rgb(0x43, 0x94, 0x64);
/// Buttons next to the green one.
pub const STONE: Color32 = Color32::from_rgb(0x2c, 0x34, 0x38);
pub const LIGHT_STONE: Color32 = Color32::from_rgb(0x3f, 0x4a, 0x4f);
/// What closes the window, while it's pointed at.
pub const EMBER: Color32 = Color32::from_rgb(0xb8, 0x3a, 0x2c);
pub const ICE: Color32 = Color32::from_rgb(0xa3, 0xd3, 0xe6);
pub const RED: Color32 = Color32::from_rgb(0xff, 0xa0, 0x90);
/// Buttons on a panel, and those that are pointed at.
pub const RAISED: Color32 = Color32::from_rgba_premultiplied(26, 26, 26, 26);
pub const POINTED_AT: Color32 = Color32::from_rgba_premultiplied(52, 52, 52, 52);
pub const LIT: Color32 = Color32::from_rgba_premultiplied(88, 88, 88, 88);

/// Under what lies on a picture, and under a whole page.
pub const GLASS: Color32 = Color32::from_rgba_premultiplied(6, 8, 10, 170);
pub const PAGE: Color32 = Color32::from_rgba_premultiplied(10, 13, 16, 240);

const GAME: &str = "taiga";

pub fn set(context: &Context) {
    let mut fonts = FontDefinitions::empty();
    // Each is for the letters that those before it don't have.
    let all = [
        (GAME, include_bytes!("../font.ttf").as_slice()),
        ("plain", epaint_default_fonts::UBUNTU_LIGHT),
        ("symbols", epaint_default_fonts::NOTO_EMOJI_REGULAR),
    ];
    let names = all.map(|(name, _)| name.to_string());
    for (name, font) in all {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(font)));
    }
    fonts.families.insert(FontFamily::Proportional, names[1..].to_vec());
    fonts.families.insert(FontFamily::Monospace, names[1..].to_vec());
    fonts.families.insert(FontFamily::Name(GAME.into()), names.to_vec());
    context.set_fonts(fonts);
    context.set_theme(egui::Theme::Dark);
    context.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        let look = &mut style.visuals;
        look.panel_fill = DARK;
        look.extreme_bg_color = Color32::TRANSPARENT;
        look.override_text_color = Some(WHITE);
        look.hyperlink_color = ICE;
        look.selection.bg_fill = PINE;
        look.selection.stroke = Stroke::new(1.0, WHITE);
        look.text_cursor.stroke = Stroke::new(2.0, WHITE);
        for state in [&mut look.widgets.inactive, &mut look.widgets.hovered, &mut look.widgets.active] {
            state.corner_radius = 0.into();
        }
    });
}

/// The game's letters, each of whose dots is about this big. It's a whole number of the screen's pixels, or some dots would
/// be wider than others.
pub fn dots(context: &Context, size: f32) -> FontId {
    let scale = context.pixels_per_point();
    let dot = (size * scale + 0.01).floor().max(1.0) / scale;
    FontId::new(8.0 * dot, FontFamily::Name(GAME.into()))
}

/// For longer texts.
pub fn plain(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
