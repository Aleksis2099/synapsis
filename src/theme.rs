use ratatui::style::{Color, Modifier, Style};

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
