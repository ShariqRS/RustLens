use std::sync::atomic::Ordering;

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Axis, Bar, BarChart, BarGroup, Block, BorderType, Borders, Cell, Chart, Clear, Dataset,
    Gauge, GraphType, Paragraph, Row, Sparkline, Table,
};
use ratatui::Frame;

use crate::app::{App, InputMode, ViewMode};
use crate::model::HogLevel;
use crate::util;

pub fn render(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    frame.render_widget(Block::new().style(app.theme.base()), area);

    match app.view_mode {
        ViewMode::Normal => {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Length(8),
                    Constraint::Min(10),
                    Constraint::Length(3),
                ])
                .split(area);

            render_header(frame, app, chunks[0]);
            render_metrics(frame, app, chunks[1]);
            render_processes(frame, app, chunks[2]);
            render_footer(frame, app, chunks[3]);
        }
        ViewMode::Graph => {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Percentage(55),
                    Constraint::Min(8),
                    Constraint::Length(3),
                ])
                .split(area);

            render_header(frame, app, chunks[0]);
            render_graph_charts(frame, app, chunks[1]);
            render_top_cpu_bars(frame, app, chunks[2]);
            render_footer(frame, app, chunks[3]);
        }
        ViewMode::Hog => {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(10),
                    Constraint::Length(3),
                ])
                .split(area);

            render_header(frame, app, chunks[0]);
            render_hog_view(frame, app, chunks[1]);
            render_footer(frame, app, chunks[2]);
        }
    }

    if let InputMode::ConfirmKill { pid } = app.mode {
        render_kill_popup(frame, app, pid, area);
    }
}

fn rounded_block<'a>(title: Line<'a>, border_style: Style) -> Block<'a> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(border_style)
        .title(title)
}

fn hog_style(level: HogLevel, app: &App) -> Option<Style> {
    match level {
        HogLevel::Normal => None,
        HogLevel::Warning => Some(
            Style::default()
                .fg(app.theme.warn)
                .add_modifier(Modifier::BOLD),
        ),
        HogLevel::Critical => Some(
            Style::default()
                .fg(app.theme.bad)
                .add_modifier(Modifier::BOLD),
        ),
    }
}

fn history_points(values: &[f64]) -> Vec<(f64, f64)> {
    if values.is_empty() {
        return vec![(0.0, 0.0)];
    }
    values
        .iter()
        .enumerate()
        .map(|(i, v)| (i as f64, v.clamp(0.0, 100.0)))
        .collect()
}

fn render_hog_view(frame: &mut Frame, app: &App, area: Rect) {
    let Some(snap) = &app.snapshot else {
        let block = rounded_block(
            Line::from(Span::styled(" RAM Hog Spotlight ", app.theme.accent_style())),
            app.theme.border_style(),
        );
        frame.render_widget(
            Paragraph::new("  Waiting for initial process snapshot...").block(block),
            area,
        );
        return;
    };

    let Some(target) = snap.spotlight_ram_process() else {
        let block = rounded_block(
            Line::from(Span::styled(" RAM Hog Spotlight ", app.theme.accent_style())),
            app.theme.border_style(),
        );
        frame.render_widget(
            Paragraph::new("  No processes available.").block(block),
            area,
        );
        return;
    };

    let level = target.hog_level(snap.mem_total);
    let ram_pct = target.ram_percent(snap.mem_total);
    let cpu_pct = target.cpu.clamp(0.0, 100.0);
    let parent_str = snap.parent_label(target);

    let accent = match hog_style(level, app) {
        Some(st) => st,
        None => app.theme.accent_style().add_modifier(Modifier::BOLD),
    };

    let status_tag = match level {
        HogLevel::Critical => " CRITICAL HOG (greater than or equal to 40% RAM) ",
        HogLevel::Warning => " RAM WARNING (greater than or equal to 20% RAM) ",
        HogLevel::Normal => " TOP RAM (BELOW 20% THRESHOLD) ",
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
        Span::styled(format!("(PID {})", target.pid), app.theme.dim_style()),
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
            app.theme.border_style(),
        ))
        .gauge_style(accent)
        .ratio((ram_pct.clamp(0.0, 100.0)) / 100.0);
    frame.render_widget(ram_gauge, rows[1]);

    let cpu_color = app.theme.usage_color(cpu_pct);
    let cpu_gauge = Gauge::default()
        .block(rounded_block(
            Line::from(vec![
                Span::styled(
                    " CPU Usage ",
                    Style::default().fg(cpu_color).add_modifier(Modifier::BOLD),
                ),
                Span::raw(format!("{cpu_pct:.1}%")),
            ]),
            app.theme.border_style(),
        ))
        .gauge_style(Style::default().fg(cpu_color))
        .ratio(f64::from(cpu_pct) / 100.0);
    frame.render_widget(cpu_gauge, rows[2]);

    let meta_line = Line::from(vec![
        Span::styled("  Parent: ", app.theme.dim_style()),
        Span::styled(
            parent_str,
            Style::default().add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("   │   Uptime: {}", util::format_duration(target.run_time)),
            app.theme.dim_style(),
        ),
    ]);
    frame.render_widget(Paragraph::new(meta_line), rows[3]);

    let hint_line = Line::from(Span::styled(
        "  Press H or v to return to Normal view  ·  h jumps to hog in table",
        app.theme.dim_style(),
    ));
    frame.render_widget(Paragraph::new(hint_line), rows[4]);
}

fn render_graph_charts(frame: &mut Frame, app: &App, area: Rect) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(area);

    let cpu_samples = app.cpu_history.to_vec();
    let mem_samples = app.mem_history.to_vec();

    let cpu_points = history_points(&cpu_samples);
    let mem_points = history_points(&mem_samples);

    let cpu_cur = cpu_samples.last().copied().unwrap_or(0.0) as f32;
    let mem_cur = mem_samples.last().copied().unwrap_or(0.0) as f32;

    let cpu_color = app.theme.usage_color(cpu_cur);
    let mem_color = app.theme.usage_color(mem_cur);

    let x_max = cpu_points
        .len()
        .max(mem_points.len())
        .saturating_sub(1)
        .max(1) as f64;
    let x_mid = x_max / 2.0;

    let cpu_dataset = Dataset::default()
        .name("CPU %")
        .marker(Marker::Braille)
        .graph_type(GraphType::Line)
        .style(Style::default().fg(cpu_color))
        .data(&cpu_points);

    let cpu_chart = Chart::new(vec![cpu_dataset])
        .block(rounded_block(
            Line::from(vec![
                Span::styled(
                    " CPU Braille Graph ",
                    Style::default().fg(cpu_color).add_modifier(Modifier::BOLD),
                ),
                Span::raw(format!("({cpu_cur:.1}%) ")),
            ]),
            app.theme.border_style(),
        ))
        .x_axis(
            Axis::default()
                .title(Span::styled("Samples", app.theme.dim_style()))
                .style(app.theme.dim_style())
                .bounds([0.0, x_max])
                .labels([
                    Span::raw("older"),
                    Span::raw(format!("{}", x_mid.round() as usize)),
                    Span::raw("now"),
                ]),
        )
        .y_axis(
            Axis::default()
                .title(Span::styled("%", app.theme.dim_style()))
                .style(app.theme.dim_style())
                .bounds([0.0, 100.0])
                .labels([Span::raw("0"), Span::raw("50"), Span::raw("100")]),
        );

    let mem_dataset = Dataset::default()
        .name("Memory %")
        .marker(Marker::Braille)
        .graph_type(GraphType::Line)
        .style(Style::default().fg(mem_color))
        .data(&mem_points);

    let mem_chart = Chart::new(vec![mem_dataset])
        .block(rounded_block(
            Line::from(vec![
                Span::styled(
                    " Memory Braille Graph ",
                    Style::default().fg(mem_color).add_modifier(Modifier::BOLD),
                ),
                Span::raw(format!("({mem_cur:.1}%) ")),
            ]),
            app.theme.border_style(),
        ))
        .x_axis(
            Axis::default()
                .title(Span::styled("Samples", app.theme.dim_style()))
                .style(app.theme.dim_style())
                .bounds([0.0, x_max])
                .labels([
                    Span::raw("older"),
                    Span::raw(format!("{}", x_mid.round() as usize)),
                    Span::raw("now"),
                ]),
        )
        .y_axis(
            Axis::default()
                .title(Span::styled("%", app.theme.dim_style()))
                .style(app.theme.dim_style())
                .bounds([0.0, 100.0])
                .labels([Span::raw("0"), Span::raw("50"), Span::raw("100")]),
        );

    frame.render_widget(cpu_chart, cols[0]);
    frame.render_widget(mem_chart, cols[1]);
}

fn render_top_cpu_bars(frame: &mut Frame, app: &App, area: Rect) {
    let mut procs = app
        .snapshot
        .as_ref()
        .map(|s| s.processes.clone())
        .unwrap_or_default();
    procs.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));

    let bars: Vec<Bar> = procs
        .into_iter()
        .take(5)
        .map(|p| {
            let val = p.cpu.clamp(0.0, 100.0).round() as u64;
            let color = app.theme.usage_color(p.cpu);
            let label = format!("{} ({})", util::truncate(&p.name, 16), p.pid);
            Bar::default()
                .label(Line::from(label))
                .value(val)
                .text_value(format!("{:.1}%", p.cpu))
                .style(Style::default().fg(color))
                .value_style(Style::default().fg(color).add_modifier(Modifier::BOLD))
        })
        .collect();

    let group = BarGroup::default().bars(&bars);

    let chart = BarChart::default()
        .block(rounded_block(
            Line::from(Span::styled(
                " Top CPU Consumers ",
                app.theme.accent_style().add_modifier(Modifier::BOLD),
            )),
            app.theme.border_style(),
        ))
        .direction(Direction::Horizontal)
        .bar_width(1)
        .bar_gap(0)
        .max(100)
        .data(group);

    frame.render_widget(chart, area);
}

fn render_header(frame: &mut Frame, app: &App, area: Rect) {
    let interval = app.interval_ms.load(Ordering::Relaxed);
    let sort_dir = if app.sort_desc { "DESC" } else { "ASC" };

    let mut spans = vec![Span::styled(
        " rtop ",
        app.theme.accent_style().add_modifier(Modifier::BOLD),
    )];

    match app.view_mode {
        ViewMode::Graph => {
            spans.push(Span::styled(
                " GRAPH ",
                app.theme.accent_style().add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::raw(" "));
        }
        ViewMode::Hog => {
            spans.push(Span::styled(
                " HOG VIEW ",
                Style::default()
                    .fg(app.theme.bad)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::raw(" "));
        }
        ViewMode::Normal => {}
    }

    if app.frozen {
        spans.push(Span::styled(
            " FROZEN ",
            Style::default()
                .fg(app.theme.bad)
                .add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::raw(" "));
    }

    match &app.snapshot {
        Some(snap) => {
            if let Some(hog) = snap.top_ram_hog() {
                let pct = hog.ram_percent(snap.mem_total);
                if let Some(style) = hog_style(hog.hog_level(snap.mem_total), app) {
                    spans.push(Span::styled(
                        format!(" HOG: {} ({pct:.1}% RAM) ", util::truncate(&hog.name, 14)),
                        style,
                    ));
                    spans.push(Span::raw(" "));
                }
            }

            spans.push(Span::styled(
                format!("{} ({}) ", snap.host, snap.os),
                app.theme.dim_style(),
            ));
            spans.push(Span::raw("│ "));
            spans.push(Span::raw(format!("Up {} ", util::format_duration(snap.uptime))));
            spans.push(Span::raw("│ "));
            spans.push(Span::raw(format!("{interval}ms ")));
            spans.push(Span::raw("│ "));
            spans.push(Span::styled(
                format!("Sort: {} {sort_dir}", app.sort_key.label()),
                app.theme.accent_style(),
            ));
        }
        None => {
            spans.push(Span::raw(format!(
                "│ Sampling initial metrics... │ {interval}ms"
            )));
        }
    }

    let header_border = if app.frozen {
        Style::default().fg(app.theme.bad)
    } else {
        app.theme.border_style()
    };

    let block = rounded_block(
        Line::from(Span::styled(" System ", app.theme.dim_style())),
        header_border,
    );

    frame.render_widget(Paragraph::new(Line::from(spans)).block(block), area);
}

fn render_metrics(frame: &mut Frame, app: &App, area: Rect) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(area);

    let (cpu_pct, cores_preview, mem_pct, mem_label) = match &app.snapshot {
        Some(snap) => {
            let cores: String = snap
                .cpu_cores
                .iter()
                .map(|c| util::level_char(*c))
                .collect();
            let mem_info = format!(
                "{} / {}",
                util::format_bytes(snap.mem_used),
                util::format_bytes(snap.mem_total)
            );
            (snap.cpu_total, cores, snap.mem_percent(), mem_info)
        }
        None => (0.0, String::new(), 0.0, "0 B / 0 B".to_string()),
    };

    let cpu_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(3)])
        .split(cols[0]);

    let cpu_color = app.theme.usage_color(cpu_pct);

    let cpu_gauge = Gauge::default()
        .block(rounded_block(
            Line::from(vec![
                Span::styled(
                    " CPU ",
                    Style::default().fg(cpu_color).add_modifier(Modifier::BOLD),
                ),
                Span::raw(format!("{cpu_pct:.1}% ")),
                Span::styled(cores_preview, app.theme.dim_style()),
            ]),
            app.theme.border_style(),
        ))
        .gauge_style(Style::default().fg(cpu_color))
        .ratio(f64::from(cpu_pct.clamp(0.0, 100.0)) / 100.0);

    let cpu_data: Vec<u64> = app
        .cpu_history
        .iter()
        .map(|v| v.clamp(0.0, 100.0).round() as u64)
        .collect();

    let cpu_spark = Sparkline::default()
        .block(rounded_block(
            Line::from(Span::styled(" CPU History ", app.theme.dim_style())),
            app.theme.border_style(),
        ))
        .data(&cpu_data)
        .max(100)
        .style(Style::default().fg(cpu_color));

    frame.render_widget(cpu_gauge, cpu_rows[0]);
    frame.render_widget(cpu_spark, cpu_rows[1]);

    let mem_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(3)])
        .split(cols[1]);

    let mem_color = app.theme.usage_color(mem_pct);

    let mem_gauge = Gauge::default()
        .block(rounded_block(
            Line::from(vec![
                Span::styled(
                    " Memory ",
                    Style::default().fg(mem_color).add_modifier(Modifier::BOLD),
                ),
                Span::raw(format!("{mem_pct:.1}% ")),
                Span::styled(format!("({mem_label}) "), app.theme.dim_style()),
            ]),
            app.theme.border_style(),
        ))
        .gauge_style(Style::default().fg(mem_color))
        .ratio(f64::from(mem_pct.clamp(0.0, 100.0)) / 100.0);

    let mem_data: Vec<u64> = app
        .mem_history
        .iter()
        .map(|v| v.clamp(0.0, 100.0).round() as u64)
        .collect();

    let mem_spark = Sparkline::default()
        .block(rounded_block(
            Line::from(Span::styled(" Memory History ", app.theme.dim_style())),
            app.theme.border_style(),
        ))
        .data(&mem_data)
        .max(100)
        .style(Style::default().fg(mem_color));

    frame.render_widget(mem_gauge, mem_rows[0]);
    frame.render_widget(mem_spark, mem_rows[1]);
}

fn render_processes(frame: &mut Frame, app: &mut App, area: Rect) {
    let mem_total = app.snapshot.as_ref().map(|s| s.mem_total).unwrap_or(0);
    let rows_vec = app.visible_processes();
    let count = rows_vec.len();
    let is_filtering = matches!(app.mode, InputMode::Filter);

    let header = Row::new([
        Cell::from("PID"),
        Cell::from("Name"),
        Cell::from("CPU %"),
        Cell::from("Memory"),
        Cell::from("Uptime"),
        Cell::from("Status"),
    ])
    .style(app.theme.accent_style().add_modifier(Modifier::BOLD))
    .height(1);

    let items: Vec<Row> = rows_vec
        .into_iter()
        .map(|p| {
            let cpu_style = Style::default().fg(app.theme.usage_color(p.cpu));
            let hog_cell_style = hog_style(p.hog_level(mem_total), app);
            let name_cell = match hog_cell_style {
                Some(st) => Cell::from(format!("! {}", util::truncate(&p.name, 34))).style(st),
                None => Cell::from(util::truncate(&p.name, 36)),
            };
            let mem_cell = match hog_cell_style {
                Some(st) => Cell::from(util::format_bytes(p.memory)).style(st),
                None => Cell::from(util::format_bytes(p.memory)),
            };

            Row::new([
                Cell::from(p.pid.to_string()).style(app.theme.dim_style()),
                name_cell,
                Cell::from(format!("{:.1}%", p.cpu)).style(cpu_style),
                mem_cell,
                Cell::from(util::format_duration(p.run_time)).style(app.theme.dim_style()),
                Cell::from(p.status),
            ])
        })
        .collect();

    let mut title_spans = vec![
        Span::styled(
            " Processes ",
            app.theme.accent_style().add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("({count}) "), app.theme.dim_style()),
    ];

    if !app.filter.trim().is_empty() {
        title_spans.push(Span::styled(
            format!("[/{}] ", app.filter),
            app.theme.accent_style(),
        ));
    }

    if app.frozen {
        title_spans.push(Span::styled(
            "[FROZEN] ",
            Style::default()
                .fg(app.theme.bad)
                .add_modifier(Modifier::BOLD),
        ));
    }

    let parent_info = app.selected_process().and_then(|sel| {
        app.snapshot
            .as_ref()
            .map(|snap| snap.parent_label(&sel))
    });

    if let Some(parent_str) = parent_info {
        title_spans.push(Span::raw("│ "));
        title_spans.push(Span::styled(
            format!("Parent: {parent_str} "),
            app.theme.dim_style(),
        ));
    }

    let border_style = if app.frozen {
        Style::default().fg(app.theme.bad)
    } else if is_filtering {
        app.theme.accent_style()
    } else {
        app.theme.border_style()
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
            .bg(app.theme.highlight_bg)
            .add_modifier(Modifier::BOLD),
    )
    .highlight_symbol("▸ ");

    frame.render_stateful_widget(table, area, &mut app.table_state);
}

fn key_hint<'a>(key: &'a str, desc: &'a str, app: &App) -> Vec<Span<'a>> {
    vec![
        Span::styled(
            format!(" {key} "),
            app.theme.accent_style().add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("{desc}  "), app.theme.dim_style()),
    ]
}

fn render_footer(frame: &mut Frame, app: &App, area: Rect) {
    let (line, border_style) = match app.mode {
        InputMode::Filter => (
            Line::from(vec![
                Span::styled(
                    " / ",
                    app.theme.accent_style().add_modifier(Modifier::BOLD),
                ),
                Span::raw(format!(" {} ", app.filter)),
                Span::styled(
                    "│ Enter/Esc: apply   Backspace: erase",
                    app.theme.dim_style(),
                ),
            ]),
            app.theme.accent_style(),
        ),
        InputMode::ConfirmKill { pid } => (
            Line::from(vec![
                Span::styled(
                    format!(" KILL PID {pid} "),
                    Style::default()
                        .fg(app.theme.bad)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(" y: confirm   n/Esc: cancel", app.theme.dim_style()),
            ]),
            Style::default().fg(app.theme.bad),
        ),
        InputMode::Normal => {
            let mut spans = Vec::new();
            spans.extend(key_hint("j/k", "move", app));
            spans.extend(key_hint("/", "filter", app));
            spans.extend(key_hint("s/S", "sort/dir", app));
            spans.extend(key_hint(
                "p",
                if app.frozen { "unfreeze" } else { "freeze" },
                app,
            ));
            spans.extend(key_hint(
                "g",
                if app.view_mode == ViewMode::Graph {
                    "table"
                } else {
                    "graph"
                },
                app,
            ));
            spans.extend(key_hint("h", "hog", app));
            spans.extend(key_hint(
                "H",
                if app.view_mode == ViewMode::Hog {
                    "table"
                } else {
                    "spotlight"
                },
                app,
            ));
            spans.extend(key_hint("Del", "kill", app));
            spans.extend(key_hint("r", "refresh", app));
            spans.extend(key_hint("+/-", "rate", app));
            spans.extend(key_hint("q", "quit", app));

            if let Some(msg) = &app.status_msg {
                spans.push(Span::raw("│ "));
                spans.push(Span::styled(msg.as_str(), app.theme.accent_style()));
            }
            (Line::from(spans), app.theme.border_style())
        }
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(border_style);

    frame.render_widget(Paragraph::new(line).block(block), area);
}

fn render_kill_popup(frame: &mut Frame, app: &App, pid: u32, area: Rect) {
    let popup = util::centered_rect(48, 7, area);
    frame.render_widget(Clear, popup);

    let target_name = app
        .selected_process()
        .filter(|p| p.pid == pid)
        .map(|p| p.name)
        .unwrap_or_else(|| "process".to_string());

    let bad_style = Style::default()
        .fg(app.theme.bad)
        .add_modifier(Modifier::BOLD);

    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::raw("  Terminate "),
            Span::styled(format!("{target_name} "), bad_style),
            Span::styled(format!("(PID {pid})"), app.theme.dim_style()),
            Span::raw("?"),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::raw("  "),
            Span::styled(" y ", bad_style),
            Span::styled(" confirm    ", app.theme.dim_style()),
            Span::styled(" n / Esc ", app.theme.accent_style()),
            Span::styled(" cancel", app.theme.dim_style()),
        ]),
    ];

    let block = rounded_block(
        Line::from(Span::styled(" End Process ", bad_style)),
        Style::default().fg(app.theme.bad),
    );

    frame.render_widget(Paragraph::new(lines).block(block), popup);
}