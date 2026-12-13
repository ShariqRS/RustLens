use std::sync::mpsc::Sender;
use std::thread;

use crossterm::event::{self, Event as CrosstermEvent, KeyEvent, KeyEventKind};

use crate::model::Snapshot;

#[derive(Debug, Clone)]
pub enum Event {
    Key(KeyEvent),
    Resize,
    Snapshot(Snapshot),
    Status(String),
}

/// Forward terminal input to the main loop.
///
/// Blocks on `event::read()` instead of polling, so the thread sleeps until there is
/// something to do. Windows reports both key *press* and key *release*, which made every
/// shortcut fire twice (e.g. `p` froze and instantly unfroze), so releases are dropped.
pub fn spawn_input(tx: Sender<Event>) {
    thread::spawn(move || {
        while let Ok(ev) = event::read() {
            let out = match ev {
                CrosstermEvent::Key(key) if key.kind != KeyEventKind::Release => Event::Key(key),
                CrosstermEvent::Resize(..) => Event::Resize,
                _ => continue,
            };
            if tx.send(out).is_err() {
                break;
            }
        }
    });
}