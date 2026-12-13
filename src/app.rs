use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::event::Event;
use crate::history::{RingBuf, HISTORY_LEN};
use crate::model::{
    Command, ProcessInfo, Snapshot, SortKey, MAX_INTERVAL_MS, MIN_INTERVAL_MS, RAM_WARN_PCT,
};
use crate::theme::Theme;

const STATUS_TTL: Duration = Duration::from_secs(4);
const INTERVAL_STEP_MS: u64 = 200;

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

    /// Indices into `snapshot.processes` after filtering and sorting. Rebuilt only when the
    /// snapshot, filter or sort changes, instead of cloning and re-sorting on every call.
    visible: Vec<usize>,
    /// Row index (into `visible`) of the highlighted process.
    pub selected: usize,
    /// First visible row of the table viewport.
    pub scroll: usize,
    /// Rows the table can show; written by the renderer, used for paging.
    pub page_size: usize,
    selected_pid: Option<u32>,
    status: Option<(String, Instant)>,
}

impl App {
    pub fn new(theme: Theme, interval_ms: Arc<AtomicU64>, command_tx: Sender<Command>) -> Self {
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
            visible: Vec::new(),
            selected: 0,
            scroll: 0,
            page_size: 10,
            selected_pid: None,
            status: None,
        }
    }

    // ---- status line ------------------------------------------------------------------

    fn set_status(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), Instant::now() + STATUS_TTL));
    }

    pub fn status_msg(&self) -> Option<&str> {
        self.status.as_ref().map(|(m, _)| m.as_str())
    }

    /// When the main loop should wake up to clear the status message.
    pub fn status_deadline(&self) -> Option<Instant> {
        self.status.as_ref().map(|(_, t)| *t)
    }

    /// Returns true if something expired and the screen needs a redraw.
    pub fn expire_status(&mut self) -> bool {
        match &self.status {
            Some((_, t)) if Instant::now() >= *t => {
                self.status = None;
                true
            }
            _ => false,
        }
    }

    // ---- events -----------------------------------------------------------------------

    pub fn handle_event(&mut self, event: Event) {
        match event {
            Event::Snapshot(snap) => {
                if self.frozen {
                    return;
                }
                self.cpu_history.push(f64::from(snap.cpu_total));
                self.mem_history.push(f64::from(snap.mem_percent()));
                self.snapshot = Some(snap);
                self.rebuild_visible();
            }
            Event::Status(msg) => self.set_status(msg),
            Event::Key(key) => self.handle_key(key),
            Event::Resize => {}
        }
    }

    // ---- process list -----------------------------------------------------------------

    pub fn visible_len(&self) -> usize {
        self.visible.len()
    }

    /// Processes after filtering and sorting, in display order.
    pub fn visible_processes(&self) -> impl Iterator<Item = &ProcessInfo> + '_ {
        let procs: &[ProcessInfo] = match &self.snapshot {
            Some(s) => &s.processes,
            None => &[],
        };
        self.visible.iter().map(move |&i| &procs[i])
    }

    pub fn process_at(&self, row: usize) -> Option<&ProcessInfo> {
        let snap = self.snapshot.as_ref()?;
        self.visible.get(row).map(|&i| &snap.processes[i])
    }

    pub fn selected_process(&self) -> Option<&ProcessInfo> {
        self.process_at(self.selected)
    }

    pub fn process_by_pid(&self, pid: u32) -> Option<&ProcessInfo> {
        self.snapshot.as_ref()?.processes.iter().find(|p| p.pid == pid)
    }

    fn row_of_pid(&self, pid: u32) -> Option<usize> {
        let snap = self.snapshot.as_ref()?;
        self.visible.iter().position(|&i| snap.processes[i].pid == pid)
    }

    fn rebuild_visible(&mut self) {
        self.visible.clear();

        if let Some(snap) = &self.snapshot {
            let query = self.filter.trim().to_lowercase();
            let numeric = !query.is_empty() && query.bytes().all(|b| b.is_ascii_digit());

            self.visible.extend(
                snap.processes
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| {
                        query.is_empty()
                            || p.name_lc.contains(&query)
                            || (numeric && p.pid.to_string().contains(&query))
                    })
                    .map(|(i, _)| i),
            );

            let procs = &snap.processes;
            let (key, desc) = (self.sort_key, self.sort_desc);
            self.visible.sort_by(|&a, &b| {
                let (a, b) = (&procs[a], &procs[b]);
                let ord = match key {
                    SortKey::Cpu => a.cpu.total_cmp(&b.cpu),
                    SortKey::Memory => a.memory.cmp(&b.memory),
                    SortKey::Pid => a.pid.cmp(&b.pid),
                    SortKey::Name => a.name_lc.cmp(&b.name_lc),
                };
                let ord = if desc { ord.reverse() } else { ord };
                // Stable, direction-independent tie-break so equal rows never jitter.
                ord.then_with(|| a.pid.cmp(&b.pid))
            });
        }

        self.restore_selection();
    }

    /// Keep the highlight on the same PID after the list changed underneath it.
    fn restore_selection(&mut self) {
        if self.visible.is_empty() {
            self.selected = 0;
            self.scroll = 0;
            self.selected_pid = None;
            return;
        }

        let found = self.selected_pid.and_then(|pid| self.row_of_pid(pid));
        self.selected = found.unwrap_or(self.selected).min(self.visible.len() - 1);
        self.selected_pid = self.process_at(self.selected).map(|p| p.pid);
    }

    fn select_row(&mut self, row: usize) {
        if self.visible.is_empty() {
            return;
        }
        self.selected = row.min(self.visible.len() - 1);
        self.selected_pid = self.process_at(self.selected).map(|p| p.pid);
    }

    fn move_selection(&mut self, delta: isize) {
        let row = self.selected.saturating_add_signed(delta);
        self.select_row(row);
    }

    /// Called by the renderer once it knows the viewport height.
    pub fn clamp_scroll(&mut self) {
        let h = self.page_size.max(1);
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + h {
            self.scroll = self.selected + 1 - h;
        }
        self.scroll = self.scroll.min(self.visible.len().saturating_sub(h));
    }

    pub fn jump_to_hog(&mut self) {
        let Some(snap) = &self.snapshot else {
            self.set_status("No process snapshot yet");
            return;
        };
        let Some(hog) = snap.top_ram_hog() else {
            self.set_status(format!(
                "No RAM hog greater than or equal to {RAM_WARN_PCT:.0}% of total RAM"
            ));
            return;
        };

        let hog_pid = hog.pid;
        let hog_name = hog.name.clone();
        let hog_pct = hog.ram_percent(snap.mem_total);

        self.view_mode = ViewMode::Normal;

        let mut cleared = false;
        if self.row_of_pid(hog_pid).is_none() && !self.filter.is_empty() {
            self.filter.clear();
            self.rebuild_visible();
            cleared = true;
        }

        match self.row_of_pid(hog_pid) {
            Some(row) => {
                self.select_row(row);
                let prefix = if cleared { "Cleared filter & jumped" } else { "Jumped" };
                self.set_status(format!(
                    "{prefix} to RAM hog: {hog_name} (PID {hog_pid}, {hog_pct:.1}% RAM)"
                ));
            }
            None => self.set_status(format!(
                "RAM hog detected: {hog_name} (PID {hog_pid}, {hog_pct:.1}% RAM)"
            )),
        }
    }

    // ---- keys -------------------------------------------------------------------------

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
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc | KeyCode::Enter => self.mode = InputMode::Normal,
            KeyCode::Backspace => {
                self.filter.pop();
                self.rebuild_visible();
            }
            KeyCode::Char('u') if ctrl => {
                self.filter.clear();
                self.rebuild_visible();
            }
            KeyCode::Up => self.move_selection(-1),
            KeyCode::Down => self.move_selection(1),
            KeyCode::Char(c) if !ctrl => {
                self.filter.push(c);
                self.rebuild_visible();
            }
            _ => {}
        }
    }

    fn handle_confirm_kill_key(&mut self, key: KeyEvent, pid: u32) {
        match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') => {
                if self.process_by_pid(pid).is_some() {
                    let _ = self.command_tx.send(Command::Kill(pid));
                } else {
                    self.set_status(format!("PID {pid} no longer exists"));
                }
                self.mode = InputMode::Normal;
            }
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                self.mode = InputMode::Normal;
                self.set_status(format!("Cancelled killing PID {pid}"));
            }
            _ => {}
        }
    }

    fn toggle_view(&mut self, target: ViewMode, label: &str) {
        if self.view_mode == target {
            self.view_mode = ViewMode::Normal;
            self.set_status("Switched to normal table view");
        } else {
            self.view_mode = target;
            self.set_status(format!("Switched to {label}"));
        }
    }

    fn change_interval(&mut self, faster: bool) {
        let cur = self.interval_ms.load(Ordering::Relaxed);
        let next = if faster {
            cur.saturating_sub(INTERVAL_STEP_MS).max(MIN_INTERVAL_MS)
        } else {
            cur.saturating_add(INTERVAL_STEP_MS).min(MAX_INTERVAL_MS)
        };
        self.interval_ms.store(next, Ordering::Relaxed);
        // Wake the collector so a shorter interval applies now, not after the old wait.
        let _ = self.command_tx.send(Command::IntervalChanged);
        self.set_status(format!("Refresh interval: {next} ms"));
    }

    fn handle_normal_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('h') => self.jump_to_hog(),
            KeyCode::Char('H') | KeyCode::Char('v') => {
                self.toggle_view(ViewMode::Hog, "RAM hog spotlight view")
            }
            KeyCode::Char('g') => self.toggle_view(ViewMode::Graph, "graphical view"),
            KeyCode::Char('p') => {
                self.frozen = !self.frozen;
                self.set_status(if self.frozen {
                    "Frozen process list & metrics"
                } else {
                    "Unfrozen live updates"
                });
            }
            KeyCode::Char('/') => self.mode = InputMode::Filter,
            KeyCode::Esc => {
                if !self.filter.is_empty() {
                    self.filter.clear();
                    self.rebuild_visible();
                }
            }
            KeyCode::Char('s') => {
                self.sort_key = self.sort_key.next();
                self.rebuild_visible();
                self.set_status(format!("Sort by {}", self.sort_key.label()));
            }
            KeyCode::Char('S') => {
                self.sort_desc = !self.sort_desc;
                self.rebuild_visible();
                let dir = if self.sort_desc { "desc" } else { "asc" };
                self.set_status(format!("Sort order: {dir}"));
            }
            KeyCode::Char('r') => {
                self.frozen = false;
                let _ = self.command_tx.send(Command::RefreshNow);
                self.set_status("Refreshing now...");
            }
            KeyCode::Char('+') | KeyCode::Char('=') => self.change_interval(true),
            KeyCode::Char('-') | KeyCode::Char('_') => self.change_interval(false),
            KeyCode::Delete | KeyCode::Char('x') => self.request_kill(),
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            KeyCode::PageDown => self.move_selection(self.page_size as isize),
            KeyCode::PageUp => self.move_selection(-(self.page_size as isize)),
            KeyCode::Home => self.select_row(0),
            KeyCode::End => self.select_row(usize::MAX),
            _ => {}
        }
    }

    fn request_kill(&mut self) {
        let Some(pid) = self.selected_process().map(|p| p.pid) else {
            return;
        };
        if pid == std::process::id() {
            self.set_status("Refusing to kill rustlens itself (use q to quit)");
        } else if pid == 0 {
            self.set_status("PID 0 is the system idle process and cannot be killed");
        } else {
            self.mode = InputMode::ConfirmKill { pid };
        }
    }
}