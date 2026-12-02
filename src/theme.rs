use ratatui::style::{Color, Modifier, Style};

use crate::cli::ThemeName;

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub text: Color,
    pub dim: Color,
    pub accent: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
    pub border: Color,
    pub highlight_bg: Color,
}

impl Theme {
    pub fn base(&self) -> Style {
        Style::new().fg(self.text)
    }

    pub fn dim_style(&self) -> Style {
        Style::new().fg(self.dim)
    }

    pub fn accent_style(&self) -> Style {
        Style::new().fg(self.accent).add_modifier(Modifier::BOLD)
    }

    pub fn border_style(&self) -> Style {
        Style::new().fg(self.border)
    }

    /// Green / yellow / red depending on how loaded something is.
    pub fn usage_color(&self, pct: f32) -> Color {
        if pct >= 85.0 {
            self.bad
        } else if pct >= 60.0 {
            self.warn
        } else {
            self.good
        }
    }
}

impl From<ThemeName> for Theme {
    fn from(name: ThemeName) -> Self {
        match name {
            ThemeName::Classic => Theme {
                text: Color::Reset,
                dim: Color::DarkGray,
                accent: Color::Cyan,
                good: Color::Green,
                warn: Color::Yellow,
                bad: Color::Red,
                border: Color::Gray,
                highlight_bg: Color::DarkGray,
            },
            ThemeName::Ocean => Theme {
                text: Color::Reset,
                dim: Color::DarkGray,
                accent: Color::LightBlue,
                good: Color::LightCyan,
                warn: Color::LightYellow,
                bad: Color::LightRed,
                border: Color::Blue,
                highlight_bg: Color::Blue,
            },
            ThemeName::Mono => Theme {
                text: Color::Reset,
                dim: Color::DarkGray,
                accent: Color::White,
                good: Color::Gray,
                warn: Color::White,
                bad: Color::White,
                border: Color::Gray,
                highlight_bg: Color::DarkGray,
            },
        }
    }
}