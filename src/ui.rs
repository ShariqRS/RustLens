use std::sync::atomic::Ordering;

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Axis, Bar, BarChart, BarGroup, Block, BorderType, Borders, Cell, Chart, Clear, Dataset,
    Gauge, GraphType, Paragraph, Row, Sparkline, Table, TableState,
};
use ratatui::Frame;

use crate::app::{App, InputMode, ViewMode};
use crate::history::{RingBuf, HISTORY_LEN};
use crate::model::{HogLevel, RAM_HOG_PCT, RAM_WARN_PCT};
use crate::theme::Theme;
use crate::util;

pub fn render(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    frame.render_widget(Block::new().style(app.theme.base()), area);

    match app.view_mode {
        ViewMode::Normal => {
            let [header, metrics, procs, footer] = Layout::vertical([
                Constraint::Length(3),
                Constraint::Length(8),
                Constraint::Min(10),
                Constraint::Length(3),
            ])
            .areas(area);

            render_header(frame, app, header);
            render_metrics(frame, app, metrics);
            render_processes(frame, app, procs);
            render_footer(frame, app, footer);
        }
        ViewMode::Graph => {
            let [header, charts, bars, footer] = Layout::vertical([
                Constraint::Length(3),
                Constraint::Percentage(55),
                Constraint::Min(8),
                Constraint::Length(3),
            ])
            .areas(area);

            render_header(frame, app, header);
            render_graph_charts(frame, app, charts);
            render_top_cpu_bars(frame, app, bars);
            render_footer(frame, app, footer);
        }
        ViewMode::Hog => {
            let [header, body, footer] = Layout::vertical([
                Constraint::Length(3),
                Constraint::Min(10),
                Constraint::Length(3),
            ])
            .areas(area);

            render_header(frame, app, header);
            render_hog_view(frame, app, body);
            render_footer(frame, app, footer);
        }
    }

    if let InputMode::ConfirmKill { pid } = app.mode {
        render_kill_popup(frame, app, pid, area);
    }
}

// ---- small style helpers ------------------------------------------------------------------

fn rounded_block<'a>(title: Line<'a>, border_style: Style) -> Block<'a> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(border_style)
        .title(title)
}

fn bold_fg(color: Color) -> Style {
    Style::default().fg(color).add_modifier(Modifier::BOLD)
}

fn hog_style(level: HogLevel, theme: &Theme) -> Option<Style> {
    match level {
        HogLevel::Normal => None,
        HogLevel::Warning => Some(bold_fg(theme.warn)),
        HogLevel::Critical => Some(bold_fg(theme.bad)),
    }
}

fn border_for(app: &App) -> Style {
    if app.frozen {
        Style::default().fg(app.theme.bad)
    } else {
        app.theme.border_style()
    }
}

// ---- hog spotlight ------------------------------------------------------------------------

fn render_hog_view(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.theme;
    let title = || Line::from(Span::styled(" RAM Hog Spotlight ", theme.accent_style()));

    let Some(snap) = &app.snapshot else {
        frame.render_widget(
            Paragraph::new("  Waiting for initial process snapshot...")
                .block(rounded_block(title(), theme.border_style())),
            area,
        );
        return;
    };

    let Some(target) = snap.spotlight_ram_process() else {
        frame.render_widget(
            Paragraph::new("  No processes available.")
                .block(rounded_block(title(), theme.border_style())),
            area,
        );
        return;
    };

    let level = target.hog_level(snap.mem_total);
    let ram_pct = target.ram_percent(snap.mem_total);
    let cpu_pct = target.cpu.clamp(0.0, 100.0);
    let parent_str = snap.parent_label(target);

    let accent = hog_style(level, theme).unwrap_or_else(|| theme.accent_style());

    let status_tag = match level {
        HogLevel::Critical => format!(" CRITICAL HOG (≥{RAM_HOG_PCT:.0}% RAM) "),
        HogLevel::Warning => format!(" RAM WARNING (≥{RAM_WARN_PCT:.0}% RAM) "),
        HogLevel::Normal => format!(" TOP RAM (BELOW {RAM_WARN_PCT:.0}% THRESHOLD) "),
    };

    let outer = rounded_block(
        Line::from(vec![
            Span::styled(" RAM Hog Spotlight ", accent),
            Span::styled(status_tag, accent),
        ]),
        accent,
    );
    let inner = outer.inner(area);
    frame.render_widget(outer, area);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(2),
            Constraint::Min(1),
        ])
        .split(inner);

    let name_line = Line::from(vec![
        Span::styled(
            format!("  {} ", util::truncate(&target.name, 48)),
            Style::default()
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
                .patch(accent),
        ),
        Span::styled(format!("(PID {})", target.pid), theme.dim_style()),
    ]);
    frame.render_widget(Paragraph::new(name_line), rows[0]);

    let ram_gauge = Gauge::default()
        .block(rounded_block(
            Line::from(vec![
                Span::styled(" RAM Share ", accent),
                Span::raw(format!(
                    "{ram_pct:.1}%  ({})",
                    util::format_bytes(target.memory)
                )),
            ]),
            theme.border_style(),
        ))
        .gauge_style(accent)
        .ratio(ram_pct.clamp(0.0, 100.0) / 100.0);
    frame.render_widget(ram_gauge, rows[1]);

    let cpu_color = theme.usage_color(cpu_pct);
    let cpu_gauge = Gauge::default()
        .block(rounded_block(
            Line::from(vec![
                Span::styled(" CPU Usage ", bold_fg(cpu_color)),
                Span::raw(format!("{cpu_pct:.1}%")),
            ]),
            theme.border_style(),
        ))
        .gauge_style(Style::default().fg(cpu_color))
        .ratio(f64::from(cpu_pct) / 100.0);
    frame.render_widget(cpu_gauge, rows[2]);

    let meta_line = Line::from(vec![
        Span::styled("  Parent: ", theme.dim_style()),
        Span::styled(parent_str, Style::default().add_modifier(Modifier::BOLD)),
        Span::styled(
            format!("   │   Uptime: {}", util::format_duration(target.run_time)),
            theme.dim_style(),
        ),
    ]);
    frame.render_widget(Paragraph::new(meta_line), rows[3]);

    let hint_line = Line::from(Span::styled(
        "  Press H or v to return to Normal view  ·  h jumps to hog in table",
        theme.dim_style(),
    ));
    frame.render_widget(Paragraph::new(hint_line), rows[4]);
}

// ---- graph view ---------------------------------------------------------------------------

/// Samples as chart points, right-aligned on a fixed x range so the graph scrolls left
/// as time passes instead of rescaling its whole x axis while the history fills up.
fn history_points(hist: &RingBuf<f64>) -> Vec<(f64, f64)> {
    let offset = HISTORY_LEN.saturating_sub(hist.len());
    hist.iter()
        .enumerate()
        .map(|(i, v)| ((offset + i) as f64, v.clamp(0.0, 100.0)))
        .collect()
}

fn history_chart<'a>(
    theme: &Theme,
    title: &'a str,
    series_name: &'a str,
    current: f32,
    points: &'a [(f64, f64)],
) -> Chart<'a> {
    let color = theme.usage_color(current);
    let dataset = Dataset::default()
        .name(series_name)
        .marker(Marker::Braille)
        .graph_type(GraphType::Line)
        .style(Style::default().fg(color))
        .data(points);

    Chart::new(vec![dataset])
        .block(rounded_block(
            Line::from(vec![
                Span::styled(title, bold_fg(color)),
                Span::raw(format!("({current:.1}%) ")),
            ]),
            theme.border_style(),
        ))
        .x_axis(
            Axis::default()
                .title(Span::styled("Samples", theme.dim_style()))
                .style(theme.dim_style())
                .bounds([0.0, (HISTORY_LEN - 1) as f64])
                .labels(["older", "now"]),
        )
        .y_axis(
            Axis::default()
                .title(Span::styled("%", theme.dim_style()))
                .style(theme.dim_style())
                .bounds([0.0, 100.0])
                .labels(["0", "50", "100"]),
        )
}

fn render_graph_charts(frame: &mut Frame, app: &App, area: Rect) {
    let [left, right] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(area);

    let cpu_points = history_points(&app.cpu_history);
    let mem_points = history_points(&app.mem_history);
    let cpu_cur = app.cpu_history.last().copied().unwrap_or(0.0) as f32;
    let mem_cur = app.mem_history.last().copied().unwrap_or(0.0) as f32;

    frame.render_widget(
        history_chart(&app.theme, " CPU Braille Graph ", "CPU %", cpu_cur, &cpu_points),
        left,
    );
    frame.render_widget(
        history_chart(&app.theme, " Memory Braille Graph ", "Memory %", mem_cur, &mem_points),
        right,
    );
}

fn render_top_cpu_bars(frame: &mut Frame, app: &App, area: Rect) {
    // The collector already sorts by CPU, so the top five are simply the first five.
    // PID 0 is the Windows "System Idle Process", which would otherwise always win.
    let bars: Vec<Bar> = app
        .snapshot
        .iter()
        .flat_map(|s| s.processes.iter())
        .filter(|p| p.pid != 0)
        .take(5)
        .map(|p| {
            let color = app.theme.usage_color(p.cpu);
            let label = format!("{} ({})", util::truncate(&p.name, 16), p.pid);
            Bar::default()
                .label(Line::from(label))
                .value(p.cpu.clamp(0.0, 100.0).round() as u64)
                .text_value(format!("{:.1}%", p.cpu))
                .style(Style::default().fg(color))
                .value_style(bold_fg(color))
        })
        .collect();

    let chart = BarChart::default()
        .block(rounded_block(
            Line::from(Span::styled(
                " Top CPU Consumers ",
                app.theme.accent_style(),
            )),
            app.theme.border_style(),
        ))
        .direction(Direction::Horizontal)
        .bar_width(1)
        .bar_gap(0)
        .max(100)
        .data(BarGroup::default().bars(&bars));

    frame.render_widget(chart, area);
}

// ---- header -------------------------------------------------------------------------------

fn render_header(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.theme;
    let interval = app.interval_ms.load(Ordering::Relaxed);
    let sort_dir = if app.sort_desc { "DESC" } else { "ASC" };

    let mut spans = vec![Span::styled(" rustlens ", theme.accent_style())];

    match app.view_mode {
        ViewMode::Graph => {
            spans.push(Span::styled(" GRAPH ", theme.accent_style()));
            spans.push(Span::raw(" "));
        }
        ViewMode::Hog => {
            spans.push(Span::styled(" HOG VIEW ", bold_fg(theme.bad)));
            spans.push(Span::raw(" "));
        }
        ViewMode::Normal => {}
    }

    if app.frozen {
        spans.push(Span::styled(" FROZEN ", bold_fg(theme.bad)));
        spans.push(Span::raw(" "));
    }

    match &app.snapshot {
        Some(snap) => {
            if let Some(hog) = snap.top_ram_hog() {
                if let Some(style) = hog_style(hog.hog_level(snap.mem_total), theme) {
                    let pct = hog.ram_percent(snap.mem_total);
                    spans.push(Span::styled(
                        format!(" HOG: {} ({pct:.1}% RAM) ", util::truncate(&hog.name, 14)),
                        style,
                    ));
                    spans.push(Span::raw(" "));
                }
            }

            spans.push(Span::styled(
                format!("{} ({}) ", snap.host, snap.os),
                theme.dim_style(),
            ));
            spans.push(Span::raw("│ "));
            spans.push(Span::raw(format!("Up {} ", util::format_duration(snap.uptime))));
            spans.push(Span::raw("│ "));
            spans.push(Span::raw(format!("{interval}ms ")));
            spans.push(Span::raw("│ "));
            spans.push(Span::styled(
                format!("Sort: {} {sort_dir}", app.sort_key.label()),
                theme.accent_style(),
            ));
        }
        None => {
            spans.push(Span::raw(format!(
                "│ Sampling initial metrics... │ {interval}ms"
            )));
        }
    }

    let block = rounded_block(
        Line::from(Span::styled(" System ", theme.dim_style())),
        border_for(app),
    );
    frame.render_widget(Paragraph::new(Line::from(spans)).block(block), area);
}

// ---- CPU / memory panels ------------------------------------------------------------------

/// A gauge on top of a sparkline of recent history.
#[allow(clippy::too_many_arguments)]
fn render_metric_panel(
    frame: &mut Frame,
    theme: &Theme,
    area: Rect,
    name: &str,
    extra: Span<'static>,
    pct: f32,
    history: &RingBuf<f64>,
    history_title: &str,
) {
    let [gauge_area, spark_area] =
        Layout::vertical([Constraint::Length(3), Constraint::Min(3)]).areas(area);
    let color = theme.usage_color(pct);

    let gauge = Gauge::default()
        .block(rounded_block(
            Line::from(vec![
                Span::styled(format!(" {name} "), bold_fg(color)),
                Span::raw(format!("{pct:.1}% ")),
                extra,
            ]),
            theme.border_style(),
        ))
        .gauge_style(Style::default().fg(color))
        .ratio(f64::from(pct.clamp(0.0, 100.0)) / 100.0);

    // Only hand the sparkline as many samples as it has columns, newest last.
    let inner_width = usize::from(spark_area.width.saturating_sub(2));
    let data: Vec<u64> = history
        .tail(inner_width)
        .map(|v| v.clamp(0.0, 100.0).round() as u64)
        .collect();

    let spark = Sparkline::default()
        .block(rounded_block(
            Line::from(Span::styled(history_title.to_string(), theme.dim_style())),
            theme.border_style(),
        ))
        .data(&data)
        .max(100)
        .style(Style::default().fg(color));

    frame.render_widget(gauge, gauge_area);
    frame.render_widget(spark, spark_area);
}

fn render_metrics(frame: &mut Frame, app: &App, area: Rect) {
    let [left, right] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(area);
    let theme = &app.theme;

    let (cpu_pct, cores_preview, mem_pct, mem_label) = match &app.snapshot {
        Some(snap) => {
            let cores: String = snap.cpu_cores.iter().map(|c| util::level_char(*c)).collect();
            let mem_info = format!(
                "{} / {}",
                util::format_bytes(snap.mem_used),
                util::format_bytes(snap.mem_total)
            );
            (snap.cpu_total, cores, snap.mem_percent(), mem_info)
        }
        None => (0.0, String::new(), 0.0, "0 B / 0 B".to_string()),
    };

    render_metric_panel(
        frame,
        theme,
        left,
        "CPU",
        Span::styled(cores_preview, theme.dim_style()),
        cpu_pct,
        &app.cpu_history,
        " CPU History ",
    );
    render_metric_panel(
        frame,
        theme,
        right,
        "Memory",
        Span::styled(format!("({mem_label}) "), theme.dim_style()),
        mem_pct,
        &app.mem_history,
        " Memory History ",
    );
}

// ---- process table ------------------------------------------------------------------------

fn render_processes(frame: &mut Frame, app: &mut App, area: Rect) {
    // Viewport = area minus the two border rows and the header row.
    app.page_size = usize::from(area.height.saturating_sub(3)).max(1);
    app.clamp_scroll();

    let theme = app.theme;
    let mem_total = app.snapshot.as_ref().map_or(0, |s| s.mem_total);
    let count = app.visible_len();
    let is_filtering = matches!(app.mode, InputMode::Filter);

    let header = Row::new(["PID", "Name", "CPU %", "Memory", "Uptime", "Status"])
        .style(theme.accent_style())
        .height(1);

    // Only build rows for what fits on screen; a busy machine can have thousands.
    let items: Vec<Row> = app
        .visible_processes()
        .skip(app.scroll)
        .take(app.page_size)
        .map(|p| {
            let cpu_style = Style::default().fg(theme.usage_color(p.cpu));
            let hog = hog_style(p.hog_level(mem_total), &theme);
            let (name_cell, mem_cell) = match hog {
                Some(st) => (
                    Cell::from(format!("! {}", util::truncate(&p.name, 34))).style(st),
                    Cell::from(util::format_bytes(p.memory)).style(st),
                ),
                None => (
                    Cell::from(util::truncate(&p.name, 36)),
                    Cell::from(util::format_bytes(p.memory)),
                ),
            };

            Row::new([
                Cell::from(p.pid.to_string()).style(theme.dim_style()),
                name_cell,
                Cell::from(format!("{:.1}%", p.cpu)).style(cpu_style),
                mem_cell,
                Cell::from(util::format_duration(p.run_time)).style(theme.dim_style()),
                Cell::from(p.status.as_str()),
            ])
        })
        .collect();

    let mut title_spans = vec![
        Span::styled(" Processes ", theme.accent_style()),
        Span::styled(format!("({count}) "), theme.dim_style()),
    ];

    if !app.filter.trim().is_empty() {
        title_spans.push(Span::styled(
            format!("[/{}] ", app.filter),
            theme.accent_style(),
        ));
    }

    if app.frozen {
        title_spans.push(Span::styled("[FROZEN] ", bold_fg(theme.bad)));
    }

    if let (Some(sel), Some(snap)) = (app.selected_process(), &app.snapshot) {
        title_spans.push(Span::raw("│ "));
        title_spans.push(Span::styled(
            format!("Parent: {} ", snap.parent_label(sel)),
            theme.dim_style(),
        ));
    }

    let border_style = if app.frozen {
        Style::default().fg(theme.bad)
    } else if is_filtering {
        theme.accent_style()
    } else {
        theme.border_style()
    };

    let table = Table::new(
        items,
        [
            Constraint::Length(8),
            Constraint::Min(22),
            Constraint::Length(9),
            Constraint::Length(12),
            Constraint::Length(11),
            Constraint::Length(11),
        ],
    )
    .header(header)
    .block(rounded_block(Line::from(title_spans), border_style))
    .row_highlight_style(
        Style::default()
            .bg(theme.highlight_bg)
            .add_modifier(Modifier::BOLD),
    )
    .highlight_symbol("▸ ");

    // The table only contains the visible slice, so the highlight is relative to it.
    let mut state = TableState::default();
    if count > 0 {
        state.select(Some(app.selected.saturating_sub(app.scroll)));
    }
    frame.render_stateful_widget(table, area, &mut state);
}

// ---- footer & popup -----------------------------------------------------------------------

fn key_hint<'a>(key: &'a str, desc: &'a str, theme: &Theme) -> [Span<'a>; 2] {
    [
        Span::styled(format!(" {key} "), theme.accent_style()),
        Span::styled(format!("{desc}  "), theme.dim_style()),
    ]
}

fn render_footer(frame: &mut Frame, app: &App, area: Rect) {
    let theme = &app.theme;

    let (line, border_style) = match app.mode {
        InputMode::Filter => (
            Line::from(vec![
                Span::styled(" / ", theme.accent_style()),
                Span::raw(format!(" {}", app.filter)),
                Span::styled("▏", theme.accent_style()),
                Span::styled(
                    "  │ Enter/Esc: apply   Ctrl+U: clear   ↑/↓: move",
                    theme.dim_style(),
                ),
            ]),
            theme.accent_style(),
        ),
        InputMode::ConfirmKill { pid } => (
            Line::from(vec![
                Span::styled(format!(" KILL PID {pid} "), bold_fg(theme.bad)),
                Span::styled(" y: confirm   n/Esc: cancel", theme.dim_style()),
            ]),
            Style::default().fg(theme.bad),
        ),
        InputMode::Normal => {
            let table_or = |active: bool, on: &'static str, off: &'static str| {
                if active { on } else { off }
            };
            let hints: [(&str, &str); 11] = [
                ("j/k", "move"),
                ("/", "filter"),
                ("s/S", "sort"),
                ("p", table_or(app.frozen, "thaw", "freeze")),
                ("g", table_or(app.view_mode == ViewMode::Graph, "table", "graph")),
                ("h", "hog"),
                ("H", table_or(app.view_mode == ViewMode::Hog, "table", "spot")),
                ("x", "kill"),
                ("r", "refresh"),
                ("+/-", "rate"),
                ("q", "quit"),
            ];
            let spans: Vec<Span> = hints
                .iter()
                .flat_map(|(k, d)| key_hint(k, d, theme))
                .collect();
            (Line::from(spans), theme.border_style())
        }
    };

    let mut block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(border_style);

    // Status messages live on the border, so they stay visible on narrow terminals
    // instead of being pushed off the end of the key hints.
    if let Some(msg) = app.status_msg() {
        block = block.title(Line::from(Span::styled(format!(" {msg} "), theme.accent_style())).right_aligned());
    }

    frame.render_widget(Paragraph::new(line).block(block), area);
}

fn render_kill_popup(frame: &mut Frame, app: &App, pid: u32, area: Rect) {
    let popup = util::centered_rect(48, 7, area);
    frame.render_widget(Clear, popup);

    let theme = &app.theme;
    let target_name = app
        .process_by_pid(pid)
        .map_or("process", |p| p.name.as_str());
    let bad_style = bold_fg(theme.bad);

    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::raw("  Terminate "),
            Span::styled(format!("{} ", util::truncate(target_name, 24)), bad_style),
            Span::styled(format!("(PID {pid})"), theme.dim_style()),
            Span::raw("?"),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::raw("  "),
            Span::styled(" y ", bad_style),
            Span::styled(" confirm    ", theme.dim_style()),
            Span::styled(" n / Esc ", theme.accent_style()),
            Span::styled(" cancel", theme.dim_style()),
        ]),
    ];

    let block = rounded_block(
        Line::from(Span::styled(" End Process ", bad_style)),
        Style::default().fg(theme.bad),
    );
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}