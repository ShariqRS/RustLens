# rtop

A fast, keyboard-first terminal system monitor built in Rust with `ratatui` and `sysinfo`. Designed to bridge heavy GUI task managers and basic command-line process lists without leaving the terminal.

## Features

* **Live System Overview:** Real-time CPU per-core activity, memory and swap usage, uptime, and a sortable process table.
* **Vim-Style Navigation & Sorting:** Move smoothly with `j`/`k` (or arrow keys), cycle sort columns (`CPU`, `Memory`, `PID`, `Name`) with `s`, and flip sort direction with `S`.
* **Instant Live Filtering:** Filter processes in real time by name or PID using `/`.
* **Parent Process Tracking:** Automatically resolves parent process names and `PPID`s so you can trace child processes back to their launcher.
* **Freeze Mode & Sampling Control:** Pause live updates with `p` to inspect spikes calmly, force an immediate refresh with `r`, and tune the refresh interval (`200 ms` to `10 s`) with `+` / `-`.
* **Braille Graphical View:** Toggle high-resolution Braille CPU and memory history graphs alongside a top-CPU bar chart using `g`.
* **RAM Hog Detection & Spotlight (`ViewMode::Hog`):** Flags processes crossing memory thresholds (`20%` warning, `40%` critical), jumps straight to the top RAM hog with `h`, and opens a dedicated Hog Spotlight card with `H` or `v`.
* **Safe Process Termination:** Press `Del` on a selected process to open a `y`/`n` confirmation prompt before sending a kill command.

## Keybindings

| Key | Action |
| --- | --- |
| `j` / `k` or `Up` / `Down` | Move selection up or down |
| `s` / `S` | Cycle sort column / toggle ascending or descending |
| `/` then `Enter` or `Esc` | Filter processes by name or PID (`Esc` clears filter in normal mode) |
| `p` | Freeze or unfreeze live snapshots |
| `+` / `-` | Decrease or increase refresh interval (`200 ms`–`10,000 ms`) |
| `r` | Force an immediate snapshot refresh |
| `g` | Toggle Braille graphical view |
| `h` | Jump to top RAM hog process |
| `H` or `v` | Toggle dedicated RAM Hog spotlight view |
| `Del` (`y` / `n`) | Prompt to kill selected process |
| `q` or `Ctrl+C` | Quit `rtop` |

## Build and Run

### Linux & macOS

1. Install Rust via [rustup.rs](https://rustup.rs) if not already installed:
   ```bash
   curl --proto '=https' --tlsv1.2 -sSf [https://sh.rustup.rs](https://sh.rustup.rs) | sh
   ```
2. Clone the repository and run in release mode:
   ```bash
   git clone [https://github.com/](https://github.com/)<your-username>/rtop.git
   cd rtop
   cargo run --release
   ```

### Windows

1. Install Rust and Microsoft Visual C++ Build Tools via `rustup.rs` or:
   ```powershell
   winget install Rustlang.Rustup
   ```
2. Clone the repository and launch in Windows Terminal or PowerShell:
   ```powershell
   git clone [https://github.com/](https://github.com/)<your-username>/rtop.git
   cd rtop
   cargo run --release
   ```

The compiled release binary is located at `target/release/rtop` (or `target\release\rtop.exe` on Windows).
