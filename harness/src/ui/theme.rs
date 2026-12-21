//! The terminal interface's two grayscale themes and the logo. The screens are drawn in the dark one; the light one
//! turns the finished frame over, so no screen has to know which theme is on.

use ratatui::{
    buffer::Buffer,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

pub const LOGO_WIDTH: u16 = 34;

fn light_color(color: Color, text: bool) -> Color {
    let gray = |v| Color::Rgb(v, v, v);
    match color {
        Color::Reset => gray(if text { 24 } else { 255 }),
        Color::White => gray(24),
        Color::Black => gray(255),
        Color::Gray => gray(80),
        Color::DarkGray => gray(125),
        Color::Rgb(r, g, b) if r == g && g == b => gray(255 - r),
        other => other,
    }
}

pub fn lighten(buffer: &mut Buffer) {
    for cell in &mut buffer.content {
        cell.fg = light_color(cell.fg, true);
        cell.bg = light_color(cell.bg, false);
    }
}

/// "cascade" in half-block letters drawn for this project: seven glyphs of four columns and four rows, one space apart,
/// so every line is `LOGO_WIDTH` (34) columns. Only the `d` uses the top row. The gray steps up by 18 from one letter
/// to the next, starting at 125, so the word brightens from left to right. The levels are true grays, so `lighten`
/// inverts them on the light theme.
pub fn logo() -> Vec<Line<'static>> {
    const C: [&str; 4] = ["    ", "▄▀▀▀", "█   ", "▀▄▄▄"];
    const A: [&str; 4] = ["    ", "▀▀▀▄", "▄▀▀█", "▀▄▄█"];
    const S: [&str; 4] = ["    ", "▄▀▀▀", " ▀▀▄", "▄▄▄▀"];
    const D: [&str; 4] = ["   █", "▄▀▀█", "█  █", "▀▄▄█"];
    const E: [&str; 4] = ["    ", "▄▀▀▄", "█▀▀▀", "▀▄▄▄"];
    (0..4)
        .map(|row| {
            let letters = [C, A, S, C, A, D, E].into_iter().zip((125..).step_by(18));
            let spans = letters.map(|(glyph, level)| {
                Span::styled(glyph[row], Style::new().fg(Color::Rgb(level, level, level)).add_modifier(Modifier::BOLD))
            });
            Line::from(spans.flat_map(|span| [Span::raw(" "), span]).skip(1).collect::<Vec<_>>())
        })
        .collect()
}
