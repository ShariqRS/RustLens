//! Plain data types shared between the collector thread and the UI.

use crate::util;

pub const RAM_WARN_PCT: f64 = 20.0;
pub const RAM_HOG_PCT: f64 = 40.0;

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

    pub fn top_ram_hog(&self) -> Option<&ProcessInfo> {
        if self.mem_total == 0 {
            return None;
        }
        self.processes
            .iter()
            .filter(|p| p.ram_percent(self.mem_total) >= RAM_WARN_PCT)
            .max_by(|a, b| {
                a.ram_percent(self.mem_total)
                    .total_cmp(&b.ram_percent(self.mem_total))
            })
    }

    /// Returns the top RAM hog if above threshold, otherwise the highest-RAM process.
    pub fn spotlight_ram_process(&self) -> Option<&ProcessInfo> {
        self.top_ram_hog().or_else(|| {
            self.processes
                .iter()
                .max_by(|a, b| a.memory.cmp(&b.memory))
        })
    }

    pub fn parent_label(&self, proc_: &ProcessInfo) -> String {
        match proc_.ppid {
            Some(ppid) => {
                if let Some(parent) = self.processes.iter().find(|p| p.pid == ppid) {
                    format!("{} ({ppid})", util::truncate(&parent.name, 24))
                } else {
                    format!("PID {ppid}")
                }
            }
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
}
