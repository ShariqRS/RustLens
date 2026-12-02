use std::time::{Duration, Instant};

use crossterm::event::{self, Event as CrosstermEvent, KeyCode, KeyModifiers};
use ratatui::layout::{Alignment, Constraint, Layout};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::DefaultTerminal;

use crate::theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Continue,
    Quit,
}

const BANNER: [&str; 5] = [
    "  ____             _   _                   ",
    " |  _ \\ _   _ ___ | |_| |    ___ _ __  ___ ",
    " | |_) | | | / __|| __| |   / _ \\ '_ \\/ __|",
    " |  _ <| |_| \\__ \\| |_| |__|  __/ | | \\__ \\",
    " |_| \\_\\\\__,_|___/ \\__|_____\\___|_| |_|___/",
];

pub fn run(terminal: &mut DefaultTerminal, theme: &Theme) -> color_eyre::Result<Outcome> {
    let start = Instant::now();
    let duration = Duration::from_millis(1200);

    while Instant::now().saturating_duration_since(start) < duration {
        terminal.draw(|frame| {
            let [top, mid, bot] = Layout::vertical([
                Constraint::Percentage(35),
                Constraint::Length(7),
                Constraint::Percentage(35),
            ])
            .areas(frame.area());

            let _ = top;
            let mut lines: Vec<Line> = BANNER
                .iter()
                .map(|line| Line::from(Span::styled(*line, theme.accent_style())))
                .collect();
            lines.push(Line::from(Span::styled(
                "Windows Terminal System Monitor — Press any key to skip, Ctrl+C to quit",
                theme.dim_style().add_modifier(Modifier::ITALIC),
            )));

            let box_widget = Paragraph::new(lines).alignment(Alignment::Center);
            frame.render_widget(box_widget, mid);

            let elapsed_pct = (Instant::now().saturating_duration_since(start).as_secs_f32()
                / duration.as_secs_f32())
            .clamp(0.0, 1.0);
            let filled = (elapsed_pct * 24.0).round() as usize;
            let bar = format!("[{}{}]", "=".repeat(filled), "-".repeat(24usize.saturating_sub(filled)));
            frame.render_widget(
                Paragraph::new(bar).alignment(Alignment::Center).style(theme.dim_style()),
                bot,
            );
        })?;

        if event::poll(Duration::from_millis(50))? {
            if let Ok(CrosstermEvent::Key(key)) = event::read() {
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                    return Ok(Outcome::Quit);
                }
                return Ok(Outcome::Continue);
            }
        }
    }

    Ok(Outcome::Continue)
}