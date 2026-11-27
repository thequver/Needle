use crate::rendering::color::Color;
use crate::rendering::kolibri::style::{Spacing, Style};
use embedded_graphics::prelude::*;

pub const BACKGROUND: u32 = 0x171717;
pub const PANEL: u32 = 0x202020;
pub const TEXT: u32 = 0xe0e0e0;
pub const MUTED: u32 = 0x999999;
pub const ACCENT: u32 = 0xebebeb;
pub const BORDER: u32 = 0x363636;
pub const SELECTED: u32 = 0x383838;
pub const HOVER: u32 = 0x2b2b2b;
pub const WARNING: u32 = 0xcccccc;

pub fn rgb(c: u32) -> Color {
    Color::rgb(c)
}
pub fn dark() -> Style<Color> {
    Style {
        background_color: rgb(BACKGROUND),
        item_background_color: rgb(PANEL),
        highlight_item_background_color: rgb(HOVER),
        border_color: rgb(BORDER),
        highlight_border_color: rgb(ACCENT),
        primary_color: rgb(SELECTED),
        secondary_color: rgb(WARNING),
        icon_color: rgb(MUTED),
        text_color: rgb(TEXT),
        default_widget_height: 24,
        highlight_border_width: 1,
        border_width: 0,
        default_font: embedded_graphics::mono_font::ascii::FONT_6X10,
        spacing: Spacing {
            item_spacing: Size::zero(),
            default_padding: Size::zero(),
            button_padding: Size::new(5, 3),
            window_border_padding: Size::zero(),
        },
    }
}
