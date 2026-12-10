//! Cyberpunk 2077 palette and shared widget styling.
//!
//! Every colour in the UI comes from here so the whole look can be retuned in
//! one place. The palette is the Night City set: near-black panels, cyber
//! yellow for anything the user acts on, red for structure and danger, cyan
//! for machine-reported numbers.

use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::border;

// ---- surfaces ---------------------------------------------------------------

pub const MAIN_BG: Color = Color::Rgb(0x08, 0x0A, 0x0D);
pub const PANEL_BG: Color = Color::Rgb(0x10, 0x15, 0x1C);
pub const SECONDARY_PANEL: Color = Color::Rgb(0x15, 0x1C, 0x26);

// ---- accents ----------------------------------------------------------------

pub const CYBER_YELLOW: Color = Color::Rgb(0xFC, 0xEE, 0x09);
pub const ON_CYBER_YELLOW: Color = Color::Rgb(0x08, 0x0A, 0x0D);
pub const YELLOW_CONTAINER: Color = Color::Rgb(0x33, 0x2E, 0x00);
pub const ON_YELLOW_CONTAINER: Color = Color::Rgb(0xFF, 0xF6, 0x8F);

pub const CYBER_RED: Color = Color::Rgb(0xFF, 0x00, 0x3C);
pub const ON_CYBER_RED: Color = Color::Rgb(0x08, 0x0A, 0x0D);
pub const RED_CONTAINER: Color = Color::Rgb(0x3B, 0x00, 0x0E);
pub const ON_RED_CONTAINER: Color = Color::Rgb(0xFF, 0x8D, 0xA1);
pub const BORDER_RED: Color = Color::Rgb(0xA8, 0x00, 0x28);

pub const PRIMARY_CYAN: Color = Color::Rgb(0x00, 0xE5, 0xFF);
pub const ON_PRIMARY_CONTAINER: Color = Color::Rgb(0x9C, 0xF0, 0xFF);
pub const SECONDARY_ORANGE: Color = Color::Rgb(0xFF, 0x8A, 0x24);
pub const PURPLE_ACCENT: Color = Color::Rgb(0xA9, 0x70, 0xFF);
pub const SUCCESS: Color = Color::Rgb(0x39, 0xE5, 0x8C);
pub const ERROR: Color = Color::Rgb(0xFF, 0x46, 0x55);

// ---- text and lines ---------------------------------------------------------

pub const PRIMARY_TEXT: Color = Color::Rgb(0xDC, 0xE6, 0xF2);
pub const SECONDARY_TEXT: Color = Color::Rgb(0x69, 0x78, 0x8A);
pub const MUTED_TEXT: Color = Color::Rgb(0x8C, 0x91, 0x9A);
pub const BORDER: Color = Color::Rgb(0x26, 0x37, 0x47);

/// A 45-degree chamfer on the top-left and bottom-right corners, the way the
/// mock cuts its panels. `╱` is the closest the box-drawing set gets to the
/// CSS `clip-path` bevel.
pub const CHAMFER: border::Set = border::Set {
    top_left: "╱",
    top_right: "┐",
    bottom_left: "└",
    bottom_right: "╱",
    vertical_left: "│",
    vertical_right: "│",
    horizontal_top: "─",
    horizontal_bottom: "─",
};

/// Panel frame colour. Focus is shown in cyber yellow; everything else sits in
/// the dim structural red so the focused pane is unmistakable at a glance.
pub fn frame(focused: bool) -> Style {
    if focused {
        Style::default().fg(CYBER_YELLOW).bg(PANEL_BG)
    } else {
        Style::default().fg(BORDER_RED).bg(PANEL_BG)
    }
}

/// A `[TITLE]` panel heading.
pub fn panel_title(focused: bool) -> Style {
    Style::default()
        .fg(if focused { CYBER_YELLOW } else { MUTED_TEXT })
        .bg(SECONDARY_PANEL)
        .add_modifier(Modifier::BOLD)
}

/// A solid chip: dark text knocked out of a bright field.
pub fn chip(bg: Color) -> Style {
    Style::default()
        .fg(ON_CYBER_YELLOW)
        .bg(bg)
        .add_modifier(Modifier::BOLD)
}

/// A dim chip used for the header's secondary actions.
pub fn chip_outline() -> Style {
    Style::default()
        .fg(PRIMARY_TEXT)
        .bg(SECONDARY_PANEL)
        .add_modifier(Modifier::BOLD)
}

pub fn label(color: Color) -> Style {
    Style::default().fg(color).add_modifier(Modifier::BOLD)
}

pub fn dim() -> Style {
    Style::default().fg(MUTED_TEXT)
}

/// The `//` separator the HUD uses between readouts.
pub const SEP: &str = " // ";
