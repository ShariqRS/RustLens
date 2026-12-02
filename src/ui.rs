use std::sync::atomic::Ordering;

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Cell, Clear, Gauge, Paragraph, Row, Sparkline, Table,
};
use ratatui::Frame;

use crate::app::{App, InputMode};
use crate::util;

pub fn render(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    frame.render_widget(Block::new().style(app.theme.base()), area);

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

fn render_header(frame: &mut Frame, app: &App, area: Rect) {
    let interval = app.interval_ms.load(Ordering::Relaxed);
    let sort_dir = if app.sort_desc { "DESC" } else { "ASC" };

    let mut spans = vec![
        Span::styled(
            " rtop ",
            app.theme.accent_style().add_modifier(Modifier::BOLD),
        ),
    ];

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
            Row::new([
                Cell::from(p.pid.to_string()).style(app.theme.dim_style()),
                Cell::from(util::truncate(&p.name, 36)),
                Cell::from(format!("{:.1}%", p.cpu)).style(cpu_style),
                Cell::from(util::format_bytes(p.memory)),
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