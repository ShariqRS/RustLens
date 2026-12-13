//! Plain data types shared between the collector thread and the UI.

use std::sync::Arc;

use crate::util;

pub const RAM_WARN_PCT: f64 = 20.0;
pub const RAM_HOG_PCT: f64 = 40.0;

pub const MIN_INTERVAL_MS: u64 = 200;
pub const MAX_INTERVAL_MS: u64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HogLevel {
    Normal,
    Warning,
    Critical,
}

#[derive(Debug, Clone)]
pub struct ProcessInfo {
    pub pid: u32,
    pub ppid: Option<u32>,
    pub name: String,
    /// Lower-cased name, computed once per sample so filtering and sorting never allocate.
    pub name_lc: String,
    /// CPU usage normalised to 0..=100 across all cores.
    pub cpu: f32,
    /// Resident memory in bytes.
    pub memory: u64,
    pub status: String,
    /// Seconds since the process started.
    pub run_time: u64,
}

impl ProcessInfo {
    pub fn ram_percent(&self, mem_total: u64) -> f64 {
        if mem_total == 0 {
            0.0
        } else {
            (self.memory as f64 / mem_total as f64) * 100.0
        }
    }

    pub fn hog_level(&self, mem_total: u64) -> HogLevel {
        let pct = self.ram_percent(mem_total);
        if pct >= RAM_HOG_PCT {
            HogLevel::Critical
        } else if pct >= RAM_WARN_PCT {
            HogLevel::Warning
        } else {
            HogLevel::Normal
        }
    }
}

/// Everything the collector reads in one sampling pass.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub host: Arc<str>,
    pub os: Arc<str>,
    pub uptime: u64,
    pub cpu_total: f32,
    pub cpu_cores: Vec<f32>,
    pub mem_used: u64,
    pub mem_total: u64,
    /// Sorted by CPU usage (descending, PID as tie-breaker) by the collector.
    pub processes: Vec<ProcessInfo>,
    top_mem_idx: Option<usize>,
    hog_idx: Option<usize>,
}

impl Snapshot {
    pub fn new(
        host: Arc<str>,
        os: Arc<str>,
        uptime: u64,
        cpu_total: f32,
        cpu_cores: Vec<f32>,
        mem_used: u64,
        mem_total: u64,
        processes: Vec<ProcessInfo>,
    ) -> Self {
        // The biggest RAM user is also the only possible "hog", so find it once here
        // instead of rescanning the process list on every frame.
        let top_mem_idx = processes
            .iter()
            .enumerate()
            .max_by_key(|(_, p)| p.memory)
            .map(|(i, _)| i);
        let hog_idx = top_mem_idx
            .filter(|&i| processes[i].ram_percent(mem_total) >= RAM_WARN_PCT);

        Self {
            host,
            os,
            uptime,
            cpu_total,
            cpu_cores,
            mem_used,
            mem_total,
            processes,
            top_mem_idx,
            hog_idx,
        }
    }

    pub fn mem_percent(&self) -> f32 {
        util::percent(self.mem_used, self.mem_total)
    }

    pub fn top_ram_hog(&self) -> Option<&ProcessInfo> {
        self.hog_idx.map(|i| &self.processes[i])
    }

    /// Returns the top RAM hog if above threshold, otherwise the highest-RAM process.
    pub fn spotlight_ram_process(&self) -> Option<&ProcessInfo> {
        self.top_mem_idx.map(|i| &self.processes[i])
    }

    pub fn parent_label(&self, proc_: &ProcessInfo) -> String {
        match proc_.ppid {
            Some(ppid) => match self.processes.iter().find(|p| p.pid == ppid) {
                Some(parent) => format!("{} ({ppid})", util::truncate(&parent.name, 24)),
                None => format!("PID {ppid}"),
            },
            None => "none".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    Cpu,
    Memory,
    Pid,
    Name,
}

impl SortKey {
    pub fn next(self) -> Self {
        match self {
            SortKey::Cpu => SortKey::Memory,
            SortKey::Memory => SortKey::Pid,
            SortKey::Pid => SortKey::Name,
            SortKey::Name => SortKey::Cpu,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SortKey::Cpu => "CPU",
            SortKey::Memory => "Memory",
            SortKey::Pid => "PID",
            SortKey::Name => "Name",
        }
    }
}

/// Messages the UI sends to the collector thread.
#[derive(Debug, Clone, Copy)]
pub enum Command {
    Kill(u32),
    /// Sample immediately instead of waiting out the current interval.
    RefreshNow,
    /// The refresh interval changed: re-plan the wait instead of sleeping out the old one.
    IntervalChanged,
}