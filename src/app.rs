use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::TableState;

use crate::event::Event;
use crate::history::{RingBuf, HISTORY_LEN};
use crate::model::{Command, ProcessInfo, SortKey, Snapshot};
use crate::theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    Filter,
    ConfirmKill { pid: u32 },
}

pub struct App {
    pub theme: Theme,
    pub interval_ms: Arc<AtomicU64>,
    pub command_tx: Sender<Command>,
    pub should_quit: bool,
    pub snapshot: Option<Snapshot>,
    pub cpu_history: RingBuf<f64>,
    pub mem_history: RingBuf<f64>,
    pub sort_key: SortKey,
    pub sort_desc: bool,
    pub filter: String,
    pub mode: InputMode,
    pub table_state: TableState,
    pub status_msg: Option<String>,
}

impl App {
    pub fn new(theme: Theme, interval_ms: Arc<AtomicU64>, command_tx: Sender<Command>) -> Self {
        let mut table_state = TableState::default();
        table_state.select(Some(0));

        Self {
            theme,
            interval_ms,
            command_tx,
            should_quit: false,
            snapshot: None,
            cpu_history: RingBuf::new(HISTORY_LEN),
            mem_history: RingBuf::new(HISTORY_LEN),
            sort_key: SortKey::Cpu,
            sort_desc: true,
            filter: String::new(),
            mode: InputMode::Normal,
            table_state,
            status_msg: None,
        }
    }

    pub fn handle_event(&mut self, event: Event) {
        match event {
            Event::Snapshot(snap) => {
                self.cpu_history.push(f64::from(snap.cpu_total));
                self.mem_history.push(f64::from(snap.mem_percent()));
                self.snapshot = Some(snap);
                self.clamp_selection();
            }
            Event::Status(msg) => {
                self.status_msg = Some(msg);
            }
            Event::Key(key) => {
                self.handle_key(key);
            }
        }
    }

    pub fn visible_processes(&self) -> Vec<ProcessInfo> {
        let Some(snap) = &self.snapshot else {
            return Vec::new();
        };

        let query = self.filter.trim().to_lowercase();
        let mut list: Vec<ProcessInfo> = snap
            .processes
            .iter()
            .filter(|p| {
                query.is_empty()
                    || p.name.to_lowercase().contains(&query)
                    || p.pid.to_string().contains(&query)
            })
            .cloned()
            .collect();

        list.sort_by(|a, b| {
            let ord = match self.sort_key {
                SortKey::Cpu => a.cpu.total_cmp(&b.cpu),
                SortKey::Memory => a.memory.cmp(&b.memory),
                SortKey::Pid => a.pid.cmp(&b.pid),
                SortKey::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            };
            if self.sort_desc {
                ord.reverse()
            } else {
                ord
            }
        });

        list
    }

    pub fn selected_process(&self) -> Option<ProcessInfo> {
        let list = self.visible_processes();
        let idx = self.table_state.selected()?;
        list.get(idx).cloned()
    }

    fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }

        match self.mode {
            InputMode::Filter => self.handle_filter_key(key),
            InputMode::ConfirmKill { pid } => self.handle_confirm_kill_key(key, pid),
            InputMode::Normal => self.handle_normal_key(key),
        }
    }

    fn handle_filter_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc | KeyCode::Enter => {
                self.mode = InputMode::Normal;
                self.clamp_selection();
            }
            KeyCode::Backspace => {
                self.filter.pop();
                self.clamp_selection();
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.filter.push(c);
                self.clamp_selection();
            }
            _ => {}
        }
    }

    fn handle_confirm_kill_key(&mut self, key: KeyEvent, pid: u32) {
        match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') => {
                let _ = self.command_tx.send(Command::Kill(pid));
                self.mode = InputMode::Normal;
            }
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                self.mode = InputMode::Normal;
                self.status_msg = Some(format!("Cancelled killing PID {pid}"));
            }
            _ => {}
        }
    }

    fn handle_normal_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('/') => {
                self.mode = InputMode::Filter;
            }
            KeyCode::Esc => {
                if !self.filter.is_empty() {
                    self.filter.clear();
                    self.clamp_selection();
                }
            }
            KeyCode::Char('s') => {
                self.sort_key = self.sort_key.next();
                self.status_msg = Some(format!("Sort by {}", self.sort_key.label()));
            }
            KeyCode::Char('S') => {
                self.sort_desc = !self.sort_desc;
                let dir = if self.sort_desc { "desc" } else { "asc" };
                self.status_msg = Some(format!("Sort order: {dir}"));
            }
            KeyCode::Char('r') => {
                let _ = self.command_tx.send(Command::RefreshNow);
                self.status_msg = Some("Refreshing now...".to_string());
            }
            KeyCode::Char('+') | KeyCode::Char('=') => {
                let cur = self.interval_ms.load(Ordering::Relaxed);
                let next = cur.saturating_sub(200).max(200);
                self.interval_ms.store(next, Ordering::Relaxed);
                self.status_msg = Some(format!("Refresh interval: {next} ms"));
            }
            KeyCode::Char('-') | KeyCode::Char('_') => {
                let cur = self.interval_ms.load(Ordering::Relaxed);
                let next = cur.saturating_add(200).min(10_000);
                self.interval_ms.store(next, Ordering::Relaxed);
                self.status_msg = Some(format!("Refresh interval: {next} ms"));
            }
            KeyCode::Delete => {
                if let Some(proc_) = self.selected_process() {
                    self.mode = InputMode::ConfirmKill { pid: proc_.pid };
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let len = self.visible_processes().len();
                if len > 0 {
                    let next = match self.table_state.selected() {
                        Some(i) => (i + 1).min(len - 1),
                        None => 0,
                    };
                    self.table_state.select(Some(next));
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                let len = self.visible_processes().len();
                if len > 0 {
                    let prev = match self.table_state.selected() {
                        Some(i) => i.saturating_sub(1),
                        None => 0,
                    };
                    self.table_state.select(Some(prev));
                }
            }
            _ => {}
        }
    }

    fn clamp_selection(&mut self) {
        let len = self.visible_processes().len();
        if len == 0 {
            self.table_state.select(None);
        } else {
            let current = self.table_state.selected().unwrap_or(0);
            self.table_state.select(Some(current.min(len - 1)));
        }
    }
}