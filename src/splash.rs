use std::time::{Duration, Instant};

use crossterm::event::{self, Event as CrosstermEvent, KeyCode, KeyEventKind, KeyModifiers};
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

const BAR_WIDTH: usize = 24;

pub fn run(terminal: &mut DefaultTerminal, theme: &Theme) -> color_eyre::Result<Outcome> {
    let start = Instant::now();
    let duration = Duration::from_millis(1200);

    let mut lines: Vec<Line> = BANNER
        .iter()
        .map(|line| Line::from(Span::styled(*line, theme.accent_style())))
        .collect();
    lines.push(Line::from(Span::styled(
        "Terminal System Monitor — Press any key to skip, Ctrl+C to quit",
        theme.dim_style().add_modifier(Modifier::ITALIC),
    )));

    loop {
        let elapsed = start.elapsed();
        if elapsed >= duration {
            return Ok(Outcome::Continue);
        }

        terminal.draw(|frame| {
            let [_, mid, bot] = Layout::vertical([
                Constraint::Percentage(35),
                Constraint::Length(7),
                Constraint::Percentage(35),
            ])
            .areas(frame.area());

            frame.render_widget(
                Paragraph::new(lines.clone()).alignment(Alignment::Center),
                mid,
            );

            let pct = (elapsed.as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0);
            let filled = (pct * BAR_WIDTH as f32).round() as usize;
            let bar = format!(
                "[{}{}]",
                "=".repeat(filled),
                "-".repeat(BAR_WIDTH.saturating_sub(filled))
            );
            frame.render_widget(
                Paragraph::new(bar)
                    .alignment(Alignment::Center)
                    .style(theme.dim_style()),
                bot,
            );
        })?;

        if event::poll(Duration::from_millis(50))? {
            // Only react to key presses (Windows also reports releases) and ignore resizes.
            if let CrosstermEvent::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Release {
                    continue;
                }
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c')
                {
                    return Ok(Outcome::Quit);
                }
                return Ok(Outcome::Continue);
            }
        }
    }
}