use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::TableState;

use crate::event::Event;
use crate::history::{RingBuf, HISTORY_LEN};
use crate::model::{Command, ProcessInfo, SortKey, Snapshot, RAM_WARN_PCT};
use crate::theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    Filter,
    ConfirmKill { pid: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Normal,
    Graph,
    Hog,
}

pub struct App {
    pub theme: Theme,
    pub interval_ms: Arc<AtomicU64>,
    pub command_tx: Sender<Command>,
    pub should_quit: bool,
    pub frozen: bool,
    pub view_mode: ViewMode,
    pub snapshot: Option<Snapshot>,
    pub cpu_history: RingBuf<f64>,
    pub mem_history: RingBuf<f64>,
    pub sort_key: SortKey,
    pub sort_desc: bool,
    pub filter: String,
    pub mode: InputMode,
    pub table_state: TableState,
    pub selected_pid: Option<u32>,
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
            frozen: false,
            view_mode: ViewMode::Normal,
            snapshot: None,
            cpu_history: RingBuf::new(HISTORY_LEN),
            mem_history: RingBuf::new(HISTORY_LEN),
            sort_key: SortKey::Cpu,
            sort_desc: true,
            filter: String::new(),
            mode: InputMode::Normal,
            table_state,
            selected_pid: None,
            status_msg: None,
        }
    }

    pub fn handle_event(&mut self, event: Event) {
        match event {
            Event::Snapshot(snap) => {
                if self.frozen {
                    return;
                }
                self.cpu_history.push(f64::from(snap.cpu_total));
                self.mem_history.push(f64::from(snap.mem_percent()));
                self.snapshot = Some(snap);
                self.sync_selection();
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
        if let Some(pid) = self.selected_pid {
            if let Some(found) = list.iter().find(|p| p.pid == pid) {
                return Some(found.clone());
            }
        }
        let idx = self.table_state.selected()?;
        list.get(idx).cloned()
    }

    pub fn jump_to_hog(&mut self) {
        let Some(snap) = &self.snapshot else {
            self.status_msg = Some("No process snapshot yet".to_string());
            return;
        };

        let Some(hog) = snap.top_ram_hog() else {
            self.status_msg = Some(format!("No RAM hog greater than or equal to {RAM_WARN_PCT:.0}% of total RAM"));
            return;
        };

        let hog_pid = hog.pid;
        let hog_name = hog.name.clone();
        let hog_pct = hog.ram_percent(snap.mem_total);

        if self.view_mode != ViewMode::Normal {
            self.view_mode = ViewMode::Normal;
        }

        let list = self.visible_processes();
        if let Some(pos) = list.iter().position(|p| p.pid == hog_pid) {
            self.selected_pid = Some(hog_pid);
            self.table_state.select(Some(pos));
            self.status_msg = Some(format!(
                "Jumped to RAM hog: {hog_name} (PID {hog_pid}, {hog_pct:.1}% RAM)"
            ));
        } else if !self.filter.is_empty() {
            self.filter.clear();
            let cleared_list = self.visible_processes();
            if let Some(pos) = cleared_list.iter().position(|p| p.pid == hog_pid) {
                self.selected_pid = Some(hog_pid);
                self.table_state.select(Some(pos));
                self.status_msg = Some(format!(
                    "Cleared filter & jumped to RAM hog: {hog_name} (PID {hog_pid}, {hog_pct:.1}% RAM)"
                ));
            }
        } else {
            self.status_msg = Some(format!(
                "RAM hog detected: {hog_name} (PID {hog_pid}, {hog_pct:.1}% RAM)"
            ));
        }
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
                self.sync_selection();
            }
            KeyCode::Backspace => {
                self.filter.pop();
                self.sync_selection();
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.filter.push(c);
                self.sync_selection();
            }
            _ => {}
        }
    }

    fn handle_confirm_kill_key(&mut self, key: KeyEvent, pid: u32) {
        match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') => {
                let still_exists = self
                    .snapshot
                    .as_ref()
                    .map(|s| s.processes.iter().any(|p| p.pid == pid))
                    .unwrap_or(false);

                if !still_exists {
                    self.status_msg = Some(format!("PID {pid} no longer exists"));
                } else {
                    let _ = self.command_tx.send(Command::Kill(pid));
                }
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
            KeyCode::Char('h') => self.jump_to_hog(),
            KeyCode::Char('H') | KeyCode::Char('v') => {
                self.view_mode = match self.view_mode {
                    ViewMode::Hog => ViewMode::Normal,
                    _ => ViewMode::Hog,
                };
                self.status_msg = Some(match self.view_mode {
                    ViewMode::Hog => "Switched to RAM hog spotlight view".to_string(),
                    _ => "Switched to normal table view".to_string(),
                });
            }
            KeyCode::Char('g') => {
                self.view_mode = match self.view_mode {
                    ViewMode::Graph => ViewMode::Normal,
                    _ => ViewMode::Graph,
                };
                self.status_msg = Some(match self.view_mode {
                    ViewMode::Graph => "Switched to graphical view".to_string(),
                    _ => "Switched to normal table view".to_string(),
                });
            }
            KeyCode::Char('p') => {
                self.frozen = !self.frozen;
                self.status_msg = Some(if self.frozen {
                    "Frozen process list & metrics".to_string()
                } else {
                    "Unfrozen live updates".to_string()
                });
                self.sync_selection();
            }
            KeyCode::Char('/') => {
                self.mode = InputMode::Filter;
            }
            KeyCode::Esc => {
                if !self.filter.is_empty() {
                    self.filter.clear();
                    self.sync_selection();
                }
            }
            KeyCode::Char('s') => {
                self.sort_key = self.sort_key.next();
                self.sync_selection();
                self.status_msg = Some(format!("Sort by {}", self.sort_key.label()));
            }
            KeyCode::Char('S') => {
                self.sort_desc = !self.sort_desc;
                self.sync_selection();
                let dir = if self.sort_desc { "desc" } else { "asc" };
                self.status_msg = Some(format!("Sort order: {dir}"));
            }
            KeyCode::Char('r') => {
                self.frozen = false;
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
                let list = self.visible_processes();
                if !list.is_empty() {
                    let next = match self.table_state.selected() {
                        Some(i) => (i + 1).min(list.len() - 1),
                        None => 0,
                    };
                    self.table_state.select(Some(next));
                    self.selected_pid = list.get(next).map(|p| p.pid);
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                let list = self.visible_processes();
                if !list.is_empty() {
                    let prev = match self.table_state.selected() {
                        Some(i) => i.saturating_sub(1),
                        None => 0,
                    };
                    self.table_state.select(Some(prev));
                    self.selected_pid = list.get(prev).map(|p| p.pid);
                }
            }
            _ => {}
        }
    }

    fn sync_selection(&mut self) {
        let list = self.visible_processes();
        if list.is_empty() {
            self.table_state.select(None);
            self.selected_pid = None;
            return;
        }

        if let Some(pid) = self.selected_pid {
            if let Some(pos) = list.iter().position(|p| p.pid == pid) {
                self.table_state.select(Some(pos));
                return;
            }
        }

        let current = self.table_state.selected().unwrap_or(0).min(list.len() - 1);
        self.table_state.select(Some(current));
        self.selected_pid = list.get(current).map(|p| p.pid);
    }
}