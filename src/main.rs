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
use std::sync::{mpsc, Arc};

use clap::Parser;
use color_eyre::Result;
use ratatui::DefaultTerminal;

use crate::app::App;
use crate::cli::Cli;
use crate::collector::Collector;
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

    while !app.should_quit {
        terminal.draw(|frame| ui::render(frame, &mut app))?;

        // Block until something happens (a new snapshot or a key press),
        // then drain whatever else has queued up so we only redraw once.
        let Ok(first) = event_rx.recv() else { break };
        app.handle_event(first);
        while let Ok(next) = event_rx.try_recv() {
            app.handle_event(next);
        }
    }

    Ok(())
}