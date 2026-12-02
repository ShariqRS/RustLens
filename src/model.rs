//! Plain data types shared between the collector thread and the UI.

use crate::util;

#[derive(Debug, Clone)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    /// CPU usage normalised to 0..=100 across all cores.
    pub cpu: f32,
    /// Resident memory in bytes.
    pub memory: u64,
    pub status: String,
    /// Seconds since the process started.
    pub run_time: u64,
}

/// Everything the collector reads in one sampling pass.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub host: String,
    pub os: String,
    pub uptime: u64,
    pub cpu_total: f32,
    pub cpu_cores: Vec<f32>,
    /// 1, 5 and 15 minute load averages (all zero on Windows).
    pub load_avg: (f64, f64, f64),
    pub mem_used: u64,
    pub mem_total: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    pub processes: Vec<ProcessInfo>,
}

impl Snapshot {
    pub fn mem_percent(&self) -> f32 {
        util::percent(self.mem_used, self.mem_total)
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
}