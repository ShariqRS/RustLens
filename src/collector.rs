use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use color_eyre::Result;
use sysinfo::{CpuRefreshKind, MemoryRefreshKind, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::event::Event;
use crate::model::{Command, ProcessInfo, Snapshot, MAX_INTERVAL_MS, MIN_INTERVAL_MS};
use crate::util;

pub struct Collector {
    sys: System,
    /// Host and OS never change while we run, so look them up once.
    host: Arc<str>,
    os: Arc<str>,
}

/// Only ask the OS for what the UI actually shows. `everything()` also reads command
/// lines, environments, disk I/O, users and more for every process on every sample.
fn process_kind() -> ProcessRefreshKind {
    ProcessRefreshKind::nothing().with_cpu().with_memory()
}

impl Collector {
    pub fn new() -> Result<Self> {
        let mut sys = System::new()?;
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, process_kind());
        thread::sleep(Duration::from_millis(MIN_INTERVAL_MS));
        sys.refresh_cpu_usage();

        let host = System::host_name().unwrap_or_else(|_| "localhost".to_string());
        let os_name = System::name().unwrap_or_else(|_| "OS".to_string());
        let os_ver = System::os_version().unwrap_or_default();
        let os = format!("{os_name} {os_ver}").trim().to_string();

        Ok(Self {
            sys,
            host: host.into(),
            os: os.into(),
        })
    }

    pub fn sample(&mut self) -> Snapshot {
        self.sys
            .refresh_cpu_specifics(CpuRefreshKind::nothing().with_usage());
        self.sys
            .refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram().with_swap());
        self.sys
            .refresh_processes_specifics(ProcessesToUpdate::All, true, process_kind());

        let cpu_cores: Vec<f32> = self.sys.cpus().iter().map(|c| c.usage()).collect();
        let cpu_total = if cpu_cores.is_empty() {
            0.0
        } else {
            cpu_cores.iter().sum::<f32>() / cpu_cores.len() as f32
        };

        let core_count = cpu_cores.len().max(1) as f32;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let mut processes: Vec<ProcessInfo> = Vec::with_capacity(self.sys.processes().len());
        for (pid, proc_) in self.sys.processes() {
            // Skip OS threads so rows represent processes rather than shared-memory worker threads
            if proc_.thread_kind().is_some() {
                continue;
            }

            let name = proc_.name().to_string_lossy().into_owned();
            processes.push(ProcessInfo {
                pid: pid.as_u32(),
                ppid: proc_.parent().map(|p| p.as_u32()),
                name_lc: name.to_lowercase(),
                name,
                cpu: (proc_.cpu_usage() / core_count).clamp(0.0, 100.0),
                memory: proc_.memory(),
                status: format!("{:?}", proc_.status()),
                // Derived from the start time (always available) so it never goes stale.
                run_time: now.saturating_sub(proc_.start_time()),
            });
        }

        // PID as a tie-breaker: the process map iterates in a different order every
        // sample, so without it rows with equal CPU would shuffle on every refresh.
        processes.sort_unstable_by(|a, b| b.cpu.total_cmp(&a.cpu).then(a.pid.cmp(&b.pid)));

        Snapshot::new(
            Arc::clone(&self.host),
            Arc::clone(&self.os),
            System::uptime().unwrap_or(0),
            cpu_total,
            cpu_cores,
            self.sys.used_memory(),
            self.sys.total_memory(),
            processes,
        )
    }

    pub fn kill_pid(&mut self, pid: u32) -> Result<String> {
        let target = sysinfo::Pid::from_u32(pid);
        match self.sys.process(target) {
            Some(proc_) => {
                let name = proc_.name().to_string_lossy().into_owned();
                if proc_.kill() {
                    Ok(format!("Terminated {name} (PID {pid})"))
                } else {
                    Err(color_eyre::eyre::eyre!(
                        "Access denied or failed to kill {name} (PID {pid})"
                    ))
                }
            }
            None => Err(color_eyre::eyre::eyre!("Process PID {pid} not found")),
        }
    }
}

pub fn spawn(
    mut collector: Collector,
    event_tx: Sender<Event>,
    command_rx: Receiver<Command>,
    interval_ms: Arc<AtomicU64>,
) {
    thread::spawn(move || {
        if event_tx.send(Event::Snapshot(collector.sample())).is_err() {
            return;
        }
        let mut last_sample = Instant::now();
        let min_gap = Duration::from_millis(MIN_INTERVAL_MS);

        loop {
            // Re-read the interval every pass, so +/- takes effect immediately
            // (IntervalChanged wakes us up) rather than after the old wait runs out.
            let wait = Duration::from_millis(
                interval_ms
                    .load(Ordering::Relaxed)
                    .clamp(MIN_INTERVAL_MS, MAX_INTERVAL_MS),
            );
            let remaining = wait.saturating_sub(last_sample.elapsed());

            let mut want_sample = false;
            match command_rx.recv_timeout(remaining) {
                Ok(cmd) => {
                    want_sample |= handle_command(&mut collector, &event_tx, cmd);
                    while let Ok(cmd) = command_rx.try_recv() {
                        want_sample |= handle_command(&mut collector, &event_tx, cmd);
                    }
                }
                Err(RecvTimeoutError::Timeout) => want_sample = true,
                Err(RecvTimeoutError::Disconnected) => break,
            }

            if !want_sample {
                continue;
            }

            // CPU usage is a delta between two refreshes, so never sample twice too close together.
            if let Some(pause) = min_gap.checked_sub(last_sample.elapsed()) {
                thread::sleep(pause);
            }
            let snap = collector.sample();
            last_sample = Instant::now();
            if event_tx.send(Event::Snapshot(snap)).is_err() {
                break;
            }
        }
    });
}

/// Returns true when the command should be followed by a fresh sample.
fn handle_command(collector: &mut Collector, event_tx: &Sender<Event>, cmd: Command) -> bool {
    match cmd {
        Command::Kill(pid) => {
            let msg = match collector.kill_pid(pid) {
                Ok(ok_msg) => ok_msg,
                Err(err) => util::truncate(&err.to_string(), 100),
            };
            let _ = event_tx.send(Event::Status(msg));
            true
        }
        Command::RefreshNow => true,
        Command::IntervalChanged => false,
    }
}