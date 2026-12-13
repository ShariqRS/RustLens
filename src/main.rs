mod app;
mod cli;
mod collector;
mod event;
mod history;
mod model;
mod splash;
mod theme;
mod ui;
mod util;

use std::sync::atomic::AtomicU64;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{mpsc, Arc};
use std::time::Instant;

use clap::Parser;
use color_eyre::Result;
use ratatui::DefaultTerminal;

use crate::app::App;
use crate::cli::Cli;
use crate::collector::Collector;
use crate::event::Event;
use crate::theme::Theme;

fn main() -> Result<()> {
    color_eyre::install()?;
    let cli = Cli::parse();

    let collector = Collector::new()?;

    let mut terminal = ratatui::init();
    let result = run(&mut terminal, &cli, collector);
    ratatui::restore();
    result
}

fn run(terminal: &mut DefaultTerminal, cli: &Cli, collector: Collector) -> Result<()> {
    let (event_tx, event_rx) = mpsc::channel();
    let (command_tx, command_rx) = mpsc::channel();
    let interval_ms = Arc::new(AtomicU64::new(cli.refresh));

    let theme = Theme::from(cli.theme);
    let input_tx = event_tx.clone();

    collector::spawn(collector, event_tx, command_rx, Arc::clone(&interval_ms));

    if !cli.no_splash && splash::run(terminal, &theme)? == splash::Outcome::Quit {
        return Ok(());
    }
    event::spawn_input(input_tx);

    let mut app = App::new(theme, interval_ms, command_tx);

    // The first snapshot is usually already waiting after the splash; apply it before the
    // first frame so we don't flash a "Sampling..." screen for one frame.
    while let Ok(ev) = event_rx.try_recv() {
        app.handle_event(ev);
    }

    while !app.should_quit {
        terminal.draw(|frame| ui::render(frame, &mut app))?;

        // Sleep until something happens (a snapshot, a key press, a resize, or the status
        // message timing out), then drain whatever else queued up so we only redraw once.
        let first: Option<Event> = match app.status_deadline() {
            Some(deadline) => {
                match event_rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                    Ok(ev) => Some(ev),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            None => match event_rx.recv() {
                Ok(ev) => Some(ev),
                Err(_) => break,
            },
        };

        app.expire_status();
        if let Some(ev) = first {
            app.handle_event(ev);
        }
        while let Ok(next) = event_rx.try_recv() {
            app.handle_event(next);
        }
    }

    Ok(())
}