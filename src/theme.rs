use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier, Style};

// The interface is drawn with these colors (Tokyo Night); `apply` swaps them
// for the ones of the chosen theme once the frame is done.

pub const FG: Color = Color::Rgb(192, 202, 245);
pub const DIM: Color = Color::Rgb(110, 118, 160);
pub const FAINT: Color = Color::Rgb(70, 76, 110);
pub const BLUE: Color = Color::Rgb(122, 162, 247);
pub const PURPLE: Color = Color::Rgb(187, 154, 247);
pub const CYAN: Color = Color::Rgb(125, 207, 255);
pub const GREEN: Color = Color::Rgb(158, 206, 106);
pub const YELLOW: Color = Color::Rgb(224, 175, 104);
pub const ORANGE: Color = Color::Rgb(255, 158, 100);
pub const RED: Color = Color::Rgb(247, 118, 142);
pub const PANEL: Color = Color::Rgb(26, 27, 38);
pub const PANEL2: Color = Color::Rgb(31, 35, 53);
pub const CODE_BG: Color = Color::Rgb(36, 40, 59);
pub const SEL: Color = Color::Rgb(45, 52, 82);
/// Background of text selected with the mouse.
pub const SELECT: Color = Color::Rgb(58, 78, 132);
pub const HOVER: Color = Color::Rgb(37, 42, 65);
pub const BORDER: Color = Color::Rgb(59, 66, 97);

/// Colors a chat group can have, in the order they are given out.
pub const GROUP_COLORS: [Color; 7] = [BLUE, GREEN, ORANGE, PURPLE, CYAN, YELLOW, RED];

pub fn fg(c: Color) -> Style {
    Style::default().fg(c)
}
pub fn bold(c: Color) -> Style {
    Style::default().fg(c).add_modifier(Modifier::BOLD)
}
pub fn italic(c: Color) -> Style {
    Style::default().fg(c).add_modifier(Modifier::ITALIC)
}

pub const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

const BASE: [Color; 17] = [
    FG, DIM, FAINT, BLUE, PURPLE, CYAN, GREEN, YELLOW, ORANGE, RED, PANEL, PANEL2, CODE_BG, SEL, SELECT, HOVER, BORDER,
];

pub struct Theme {
    pub name: &'static str,
    /// Background of the chat, then the colors in the order of `BASE`.
    bg: u32,
    colors: [u32; 17],
}

/// The first one uses `BASE` as it is, over the background of the terminal.
pub const THEMES: [Theme; 5] = [
    Theme { name: "Tokyo Night", bg: 0, colors: [0; 17] },
    Theme {
        name: "Catppuccin",
        bg: 0x1e1e2e,
        colors: [
            0xcdd6f4, 0x9399b2, 0x6c7086, 0x89b4fa, 0xcba6f7, 0x89dceb, 0xa6e3a1, 0xf9e2af, 0xfab387, 0xf38ba8,
            0x181825, 0x26263a, 0x313244, 0x3b3d52, 0x4a4f6e, 0x2b2c3f, 0x45475a,
        ],
    },
    Theme {
        name: "Gruvbox",
        bg: 0x282828,
        colors: [
            0xebdbb2, 0xa89984, 0x7c6f64, 0x83a598, 0xd3869b, 0x8ec07c, 0xb8bb26, 0xfabd2f, 0xfe8019, 0xfb4934,
            0x1d2021, 0x32302f, 0x3c3836, 0x403b38, 0x665c54, 0x35312f, 0x504945,
        ],
    },
    Theme {
        name: "Nord",
        bg: 0x2e3440,
        colors: [
            0xd8dee9, 0x97a3ba, 0x6c7a96, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xa3be8c, 0xebcb8b, 0xd08770, 0xe07f89,
            0x292e39, 0x353c4a, 0x3b4252, 0x434c5e, 0x56647f, 0x3b4252, 0x4c566a,
        ],
    },
    Theme {
        name: "Claro",
        bg: 0xeff1f5,
        colors: [
            0x4c4f69, 0x6c6f85, 0x9ca0b0, 0x1e66f5, 0x8839ef, 0x04779b, 0x2f8020, 0xa86400, 0xc04a00, 0xd20f39,
            0xe6e9ef, 0xf7f8fb, 0xdce0e8, 0xccd0da, 0xb3c5f0, 0xdfe3ea, 0xbcc0cc,
        ],
    },
];

/// Whether a theme would swap this color for its own.
pub fn is_base(c: Color) -> bool {
    BASE.contains(&c)
}

/// Position of a theme by its name; the first one if it is unknown.
pub fn index(name: &str) -> usize {
    THEMES.iter().position(|t| t.name == name).unwrap_or(0)
}

pub fn apply(buf: &mut Buffer, theme: usize) {
    if theme == 0 {
        return;
    }
    let t = &THEMES[theme];
    let swap = |c: Color, default: u32| match BASE.iter().position(|b| *b == c) {
        Some(i) => Color::from_u32(t.colors[i]),
        None if c == Color::Reset => Color::from_u32(default),
        None => c,
    };
    for cell in &mut buf.content {
        cell.fg = swap(cell.fg, t.colors[0]);
        cell.bg = swap(cell.bg, t.bg);
    }
}

/// Escape sequence that gives the text cursor the color of the theme.
pub fn cursor_color(theme: usize) -> String {
    if theme == 0 { RESET_CURSOR.into() } else { format!("\x1b]12;#{:06x}\x07", THEMES[theme].colors[0]) }
}

pub const RESET_CURSOR: &str = "\x1b]112\x07";

#[cfg(test)]
mod tests {
    use super::*;

    /// Every theme can be read: text 4.5:1, the accents and dim text 3:1.
    #[test]
    fn contrast() {
        let lum = |c: u32| {
            let f = |s: u32| {
                let v = (c >> s & 255) as f64 / 255.0;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(16) + 0.7152 * f(8) + 0.0722 * f(0)
        };
        for t in &THEMES[1..] {
            // Chat, side panel, dialogs, code and the selected row.
            for bg in [t.bg, t.colors[10], t.colors[11], t.colors[12], t.colors[13]] {
                for (i, &c) in t.colors[..10].iter().enumerate().filter(|(i, _)| *i != 2) {
                    let (a, b) = (lum(c).max(lum(bg)), lum(c).min(lum(bg)));
                    let (ratio, min) = ((a + 0.05) / (b + 0.05), if i == 0 { 4.5 } else { 3.0 });
                    assert!(ratio >= min, "{}: color {i} on {bg:06x} is {ratio:.2}", t.name);
                }
            }
        }
        assert_eq!((index("Nord"), index("otro"), index("")), (3, 0, 0));
    }
}
