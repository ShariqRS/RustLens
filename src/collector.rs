use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use color_eyre::Result;
use sysinfo::{CpuRefreshKind, MemoryRefreshKind, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::event::Event;
use crate::model::{Command, ProcessInfo, Snapshot};
use crate::util;

pub struct Collector {
    sys: System,
}

impl Collector {
    pub fn new() -> Result<Self> {
        let mut sys = System::new()?;
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        sys.refresh_processes(ProcessesToUpdate::All, true);
        thread::sleep(Duration::from_millis(200));
        sys.refresh_cpu_usage();

        Ok(Self { sys })
    }

    pub fn sample(&mut self) -> Snapshot {
        self.sys
            .refresh_cpu_specifics(CpuRefreshKind::everything());
        self.sys
            .refresh_memory_specifics(MemoryRefreshKind::everything());
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::everything(),
        );

        let cpu_cores: Vec<f32> = self.sys.cpus().iter().map(|c| c.usage()).collect();
        let cpu_total = if cpu_cores.is_empty() {
            0.0
        } else {
            cpu_cores.iter().sum::<f32>() / cpu_cores.len() as f32
        };

        let core_count = cpu_cores.len().max(1) as f32;
        let mut processes: Vec<ProcessInfo> = Vec::new();
        for (pid, proc_) in self.sys.processes() {
            // Skip OS threads so rows represent processes rather than shared-memory worker threads
            if proc_.thread_kind().is_some() {
                continue;
            }

            processes.push(ProcessInfo {
                pid: pid.as_u32(),
                ppid: proc_.parent().map(|p| p.as_u32()),
                name: proc_.name().to_string_lossy().into_owned(),
                cpu: (proc_.cpu_usage() / core_count).clamp(0.0, 100.0),
                memory: proc_.memory(),
                status: format!("{:?}", proc_.status()),
                run_time: proc_.run_time(),
            });
        }

        processes.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));

        let load_avg = System::load_average()
            .map(|l| (l.one, l.five, l.fifteen))
            .unwrap_or((0.0, 0.0, 0.0));

        let host = System::host_name().unwrap_or_else(|_| "localhost".to_string());
        let os_name = System::name().unwrap_or_else(|_| "OS".to_string());
        let os_ver = System::os_version().unwrap_or_default();
        let os = format!("{os_name} {os_ver}").trim().to_string();
        let uptime = System::uptime().unwrap_or(0);

        Snapshot {
            host,
            os,
            uptime,
            cpu_total,
            cpu_cores,
            load_avg,
            mem_used: self.sys.used_memory(),
            mem_total: self.sys.total_memory(),
            swap_used: self.sys.used_swap(),
            swap_total: self.sys.total_swap(),
            processes,
        }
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
        let initial = collector.sample();
        if event_tx.send(Event::Snapshot(initial)).is_err() {
            return;
        }

        let mut last_sample = Instant::now();

        loop {
            let wait_ms = interval_ms.load(Ordering::Relaxed).clamp(200, 10_000);
            let elapsed = last_sample.elapsed();
            let remaining = Duration::from_millis(wait_ms).saturating_sub(elapsed);

            match command_rx.recv_timeout(remaining) {
                Ok(cmd) => {
                    handle_command(&mut collector, &event_tx, cmd);
                    drain_commands(&mut collector, &event_tx, &command_rx);
                    if last_sample.elapsed() >= Duration::from_millis(200) {
                        let snap = collector.sample();
                        last_sample = Instant::now();
                        if event_tx.send(Event::Snapshot(snap)).is_err() {
                            break;
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    let snap = collector.sample();
                    last_sample = Instant::now();
                    if event_tx.send(Event::Snapshot(snap)).is_err() {
                        break;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    });
}

fn drain_commands(
    collector: &mut Collector,
    event_tx: &Sender<Event>,
    command_rx: &Receiver<Command>,
) {
    while let Ok(cmd) = command_rx.try_recv() {
        handle_command(collector, event_tx, cmd);
    }
}

fn handle_command(collector: &mut Collector, event_tx: &Sender<Event>, cmd: Command) {
    match cmd {
        Command::Kill(pid) => {
            let msg = match collector.kill_pid(pid) {
                Ok(ok_msg) => ok_msg,
                Err(err) => util::truncate(&err.to_string(), 100),
            };
            let _ = event_tx.send(Event::Status(msg));
        }
        Command::RefreshNow => {
            let snap = collector.sample();
            let _ = event_tx.send(Event::Snapshot(snap));
        }
    }
}