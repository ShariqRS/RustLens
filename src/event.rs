use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use crossterm::event::{self, Event as CrosstermEvent, KeyEvent};

use crate::model::Snapshot;

#[derive(Debug, Clone)]
pub enum Event {
    Key(KeyEvent),
    Snapshot(Snapshot),
    Status(String),
}

pub fn spawn_input(tx: Sender<Event>) {
    thread::spawn(move || loop {
        if event::poll(Duration::from_millis(100)).unwrap_or(false) {
            if let Ok(CrosstermEvent::Key(key)) = event::read() {
                if tx.send(Event::Key(key)).is_err() {
                    break;
                }
            }
        }
    });
}