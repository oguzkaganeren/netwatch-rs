use crate::dns::DnsManagerState;
use crate::i18n::Strings;
use crate::monitor::{
    ConnectionState, HealthGrade, LogSeverity, MonitorState, ProbeStats, format_rate,
};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    symbols,
    text::{Line, Span},
    widgets::{
        Axis, Block, Borders, Cell, Chart, Clear, Dataset, GraphType, List, ListItem, Paragraph,
        Row, Table, TableState, Wrap,
    },
};

const GREEN: Color = Color::Rgb(80, 220, 140);
const AMBER: Color = Color::Rgb(245, 194, 72);
const RED: Color = Color::Rgb(243, 100, 120);
const CYAN: Color = Color::Rgb(100, 210, 255);
const BLUE: Color = Color::Rgb(130, 170, 255);
const PURPLE: Color = Color::Rgb(190, 145, 255);
const MUTED: Color = Color::Rgb(135, 145, 165);
const TEXT: Color = Color::Rgb(225, 232, 245);
const BADGE_BG: Color = Color::Rgb(30, 34, 48);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Dashboard,
    Report,
    Logs,
    Dns,
}

impl ActiveTab {
    pub fn next(self) -> Self {
        match self {
            Self::Dashboard => Self::Report,
            Self::Report => Self::Logs,
            Self::Logs => Self::Dns,
            Self::Dns => Self::Dashboard,
        }
    }
}

pub struct UiState {
    pub tab: ActiveTab,
    pub scroll_offset: usize,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            tab: ActiveTab::Dashboard,
            scroll_offset: 0,
        }
    }
}

pub fn render(frame: &mut Frame, monitor: &MonitorState, dns: &DnsManagerState, ui: &UiState) {
    let s = monitor.strings();
    let area = frame.area();
    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(12),
            Constraint::Length(1),
        ])
        .split(area);

    render_header(frame, root[0], monitor, ui, &s);

    match ui.tab {
        ActiveTab::Dashboard => render_dashboard(frame, root[1], monitor, ui, &s),
        ActiveTab::Report => render_report_tab(frame, root[1], monitor, ui, &s),
        ActiveTab::Logs => render_logs_tab(frame, root[1], monitor, ui, &s),
        ActiveTab::Dns => render_dns_tab(frame, root[1], dns, &s),
    }

    render_footer(frame, root[2], monitor, ui, &s);

    if ui.tab == ActiveTab::Dns && dns.custom_modal_open {
        render_custom_dns_modal(frame, area, dns, &s);
    }
}

fn state_color(st: ConnectionState) -> Color {
    match st {
        ConnectionState::Initializing => CYAN,
        ConnectionState::Online => GREEN,
        ConnectionState::Degraded => AMBER,
        ConnectionState::Offline => RED,
    }
}

fn grade_color(grade: HealthGrade) -> Color {
    match grade {
        HealthGrade::Starting => CYAN,
        HealthGrade::Excellent | HealthGrade::Good => GREEN,
        HealthGrade::Fair => AMBER,
        HealthGrade::Poor => RED,
    }
}

fn render_header(
    frame: &mut Frame,
    area: Rect,
    monitor: &MonitorState,
    ui: &UiState,
    s: &Strings,
) {
    let st_color = state_color(monitor.state);
    let badge_icon = match monitor.state {
        ConnectionState::Initializing => "◌",
        ConnectionState::Online => "●",
        ConnectionState::Degraded => "▲",
        ConnectionState::Offline => "✖",
    };

    let mut left_spans = vec![
        Span::styled(
            " NETWATCH ",
            Style::default()
                .fg(Color::Black)
                .bg(CYAN)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            format!(" {badge_icon} {} ", s.state_label(monitor.state)),
            Style::default()
                .fg(Color::Black)
                .bg(st_color)
                .add_modifier(Modifier::BOLD),
        ),
    ];

    if monitor.paused {
        left_spans.push(Span::raw(" "));
        left_spans.push(Span::styled(
            format!(" {} ", s.paused_badge()),
            Style::default()
                .fg(Color::Black)
                .bg(AMBER)
                .add_modifier(Modifier::BOLD),
        ));
    }

    let iface_desc = if let Some(ref wifi) = monitor.iface.wifi {
        let ssid = wifi.ssid.as_deref().unwrap_or("Wi-Fi");
        let sig = wifi
            .signal_dbm
            .map(|d| format!(" {d}dBm"))
            .unwrap_or_default();
        format!("{} ({}{})", monitor.iface.name, ssid, sig)
    } else if !monitor.iface.name.is_empty() {
        format!("{} (Eth)", monitor.iface.name)
    } else {
        s.detecting().to_string()
    };

    left_spans.push(Span::styled("  │ ", Style::default().fg(MUTED)));
    left_spans.push(Span::styled(iface_desc, Style::default().fg(TEXT)));
    left_spans.push(Span::styled("  │ ", Style::default().fg(MUTED)));
    left_spans.push(Span::styled(
        format!("↓{}", format_rate(monitor.rx_bytes_per_sec)),
        Style::default().fg(GREEN),
    ));
    left_spans.push(Span::raw(" "));
    left_spans.push(Span::styled(
        format!("↑{}", format_rate(monitor.tx_bytes_per_sec)),
        Style::default().fg(BLUE),
    ));

    let elapsed = s.format_duration(monitor.started_instant.elapsed().as_secs() as f64);
    let outages_cnt = monitor.hard_outage_count();
    let stalls_cnt = monitor.stall_count();
    let outage_color = if outages_cnt == 0 { GREEN } else { RED };
    let stall_color = if stalls_cnt == 0 { GREEN } else { AMBER };

    let tab_style = |active: bool| {
        if active {
            Style::default()
                .fg(Color::Black)
                .bg(TEXT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(MUTED).bg(BADGE_BG)
        }
    };

    let right_line = Line::from(vec![
        Span::styled(s.header_uptime(), Style::default().fg(MUTED)),
        Span::styled(
            format!("{:.1}%", monitor.uptime_percent()),
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" │ ", Style::default().fg(MUTED)),
        Span::styled(s.header_drops(), Style::default().fg(MUTED)),
        Span::styled(
            format!("{outages_cnt}"),
            Style::default()
                .fg(outage_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(s.header_stalls(), Style::default().fg(MUTED)),
        Span::styled(
            format!("{stalls_cnt}"),
            Style::default()
                .fg(stall_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!(" ({elapsed}) "), Style::default().fg(MUTED)),
        Span::styled(
            format!(" {} ", s.tab_live()),
            tab_style(ui.tab == ActiveTab::Dashboard),
        ),
        Span::raw(" "),
        Span::styled(
            format!(" {} ", s.tab_report()),
            tab_style(ui.tab == ActiveTab::Report),
        ),
        Span::raw(" "),
        Span::styled(
            format!(" {} ", s.tab_logs()),
            tab_style(ui.tab == ActiveTab::Logs),
        ),
        Span::raw(" "),
        Span::styled(
            format!(" {} ", s.tab_dns()),
            tab_style(ui.tab == ActiveTab::Dns),
        ),
    ]);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(st_color));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let right_width = (right_line.width() as u16).min(inner.width.saturating_sub(18));
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(18), Constraint::Length(right_width)])
        .split(inner);

    frame.render_widget(Paragraph::new(Line::from(left_spans)), cols[0]);
    frame.render_widget(
        Paragraph::new(right_line).alignment(Alignment::Right),
        cols[1],
    );
}

fn render_health_panel(frame: &mut Frame, area: Rect, monitor: &MonitorState, s: &Strings) {
    let health = monitor.health_summary();
    let accent = grade_color(health.grade);

    let mut top_spans = vec![
        Span::styled(
            format!(" {} ", health.badge),
            Style::default()
                .fg(Color::Black)
                .bg(accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("  {}: {}/100  │  ", s.health_score_label(), health.score),
            Style::default().fg(accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            health.headline,
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        ),
    ];

    if let Some(ref wifi) = monitor.iface.wifi {
        if let Some(dbm) = wifi.signal_dbm {
            let quality = s.wifi_signal_quality(dbm);
            let q_color = if dbm >= -67 {
                GREEN
            } else if dbm >= -75 {
                AMBER
            } else {
                RED
            };
            top_spans.push(Span::styled("   │  Wi-Fi: ", Style::default().fg(MUTED)));
            top_spans.push(Span::styled(
                quality,
                Style::default().fg(q_color).add_modifier(Modifier::BOLD),
            ));
        }
    }

    let lines = vec![
        Line::from(top_spans),
        Line::from(vec![
            Span::styled(" ↳ ", Style::default().fg(accent)),
            Span::styled(health.advice, Style::default().fg(MUTED)),
        ]),
    ];

    let block = Block::default()
        .title(Span::styled(
            s.health_panel_title(),
            Style::default().fg(accent).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(accent));

    frame.render_widget(
        Paragraph::new(lines).wrap(Wrap { trim: true }).block(block),
        area,
    );
}

fn render_dashboard(
    frame: &mut Frame,
    area: Rect,
    monitor: &MonitorState,
    ui: &UiState,
    s: &Strings,
) {
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4),
            Constraint::Length(5),
            Constraint::Percentage(38),
            Constraint::Length(3),
            Constraint::Min(6),
        ])
        .split(area);

    render_health_panel(frame, sections[0], monitor, s);
    render_probe_cards(frame, sections[1], monitor, s);
    render_latency_chart(frame, sections[2], monitor, s);
    render_timeline_bar(frame, sections[3], monitor, s);
    render_outages_table(
        frame,
        sections[4],
        monitor,
        ui.scroll_offset,
        s.recent_incidents_title(),
        s,
    );
}

fn render_probe_cards(frame: &mut Frame, area: Rect, monitor: &MonitorState, s: &Strings) {
    let cards = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Ratio(1, 5),
            Constraint::Ratio(1, 5),
            Constraint::Ratio(1, 5),
            Constraint::Ratio(1, 5),
            Constraint::Ratio(1, 5),
        ])
        .split(area);

    let probes = [
        (s.probe_gateway(), &monitor.gateway_stats, PURPLE),
        (s.probe_primary_wan(), &monitor.primary_wan_stats, BLUE),
        (s.probe_secondary_wan(), &monitor.secondary_wan_stats, BLUE),
        (s.probe_dns(), &monitor.dns_stats, AMBER),
        (s.probe_web(), &monitor.target_stats, CYAN),
    ];

    for (idx, (label, stats, accent)) in probes.into_iter().enumerate() {
        render_single_probe_card(
            frame,
            cards[idx],
            label,
            stats,
            accent,
            monitor.config.high_latency_ms,
            s,
        );
    }
}

fn render_single_probe_card(
    frame: &mut Frame,
    area: Rect,
    label: &str,
    stats: &ProbeStats,
    accent: Color,
    high_latency_ms: f64,
    s: &Strings,
) {
    let (border_color, value_span) = if stats.total_sent == 0 {
        (
            MUTED,
            Span::styled(s.card_measuring(), Style::default().fg(MUTED)),
        )
    } else if !stats.last_ok {
        (
            RED,
            Span::styled(
                format!("{} ({}x)", s.card_down(), stats.consecutive_failures),
                Style::default().fg(RED).add_modifier(Modifier::BOLD),
            ),
        )
    } else if let Some(ms) = stats.last_ms {
        let is_slow = ms > high_latency_ms;
        let c = if is_slow { AMBER } else { GREEN };
        (
            if is_slow { AMBER } else { accent },
            Span::styled(
                format!("{ms:.1} ms"),
                Style::default().fg(c).add_modifier(Modifier::BOLD),
            ),
        )
    } else {
        (GREEN, Span::styled("OK", Style::default().fg(GREEN)))
    };

    let avg_str = stats
        .avg_ms()
        .map(|v| format!("{v:.1}ms"))
        .unwrap_or_else(|| "-".into());
    let jtr_str = stats
        .jitter_ms()
        .map(|v| format!("{v:.1}ms"))
        .unwrap_or_else(|| "-".into());
    let loss = stats.loss_percent();
    let loss_color = if loss == 0.0 {
        GREEN
    } else if loss < 5.0 {
        AMBER
    } else {
        RED
    };

    let lines = vec![
        Line::from(vec![
            value_span,
            Span::raw("  "),
            Span::styled(
                truncate(&stats.target, area.width.saturating_sub(14) as usize),
                Style::default().fg(MUTED),
            ),
        ]),
        Line::from(vec![
            Span::styled(s.card_avg(), Style::default().fg(MUTED)),
            Span::styled(avg_str, Style::default().fg(TEXT)),
            Span::styled(s.card_jitter(), Style::default().fg(MUTED)),
            Span::styled(jtr_str, Style::default().fg(TEXT)),
        ]),
        Line::from(vec![
            Span::styled(s.card_loss(), Style::default().fg(MUTED)),
            Span::styled(
                format!("{loss:.1}%"),
                Style::default().fg(loss_color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("  ({}/{})", stats.total_ok, stats.total_sent),
                Style::default().fg(MUTED),
            ),
        ]),
    ];

    let block = Block::default()
        .title(Span::styled(
            format!(" {label} "),
            Style::default().fg(accent).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color));

    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn build_series(stats: &ProbeStats, window: usize) -> Vec<(f64, f64)> {
    let len = stats.history.len();
    let start = len.saturating_sub(window);
    stats
        .history
        .iter()
        .skip(start)
        .enumerate()
        .filter_map(|(i, v)| v.map(|ms| (i as f64, ms)))
        .collect()
}

fn render_latency_chart(frame: &mut Frame, area: Rect, monitor: &MonitorState, s: &Strings) {
    let window = 120usize;
    let target_pts = build_series(&monitor.target_stats, window);
    let wan_pts = build_series(&monitor.primary_wan_stats, window);
    let gw_pts = build_series(&monitor.gateway_stats, window);

    let max_val = target_pts
        .iter()
        .chain(wan_pts.iter())
        .chain(gw_pts.iter())
        .map(|(_, y)| *y)
        .fold(40.0_f64, f64::max);
    let y_max = (max_val * 1.15).ceil();

    let x_max = (monitor
        .target_stats
        .history
        .len()
        .min(window)
        .saturating_sub(1))
    .max(10) as f64;

    let mut datasets = Vec::new();
    if !gw_pts.is_empty() {
        datasets.push(
            Dataset::default()
                .name(s.probe_gateway())
                .marker(symbols::Marker::Braille)
                .graph_type(GraphType::Line)
                .style(Style::default().fg(PURPLE))
                .data(&gw_pts),
        );
    }
    if !wan_pts.is_empty() {
        datasets.push(
            Dataset::default()
                .name(monitor.config.primary_ping.as_str())
                .marker(symbols::Marker::Braille)
                .graph_type(GraphType::Line)
                .style(Style::default().fg(BLUE))
                .data(&wan_pts),
        );
    }
    if !target_pts.is_empty() {
        datasets.push(
            Dataset::default()
                .name(s.probe_web())
                .marker(symbols::Marker::Braille)
                .graph_type(GraphType::Line)
                .style(Style::default().fg(CYAN))
                .data(&target_pts),
        );
    }

    let y_mid = y_max / 2.0;
    let title = s.chart_title(&monitor.config.target, monitor.resolved_ip.as_deref());

    let chart = Chart::new(datasets)
        .block(
            Block::default()
                .title(Span::styled(
                    title,
                    Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
                ))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(MUTED)),
        )
        .x_axis(
            Axis::default()
                .style(Style::default().fg(MUTED))
                .bounds([0.0, x_max])
                .labels(vec![
                    Span::raw(format!("-{}s", x_max as usize)),
                    Span::raw(s.now_label()),
                ]),
        )
        .y_axis(
            Axis::default()
                .style(Style::default().fg(MUTED))
                .bounds([0.0, y_max])
                .labels(vec![
                    Span::raw("0"),
                    Span::raw(format!("{y_mid:.0}")),
                    Span::raw(format!("{y_max:.0}")),
                ]),
        );

    frame.render_widget(chart, area);
}

fn render_timeline_bar(frame: &mut Frame, area: Rect, monitor: &MonitorState, s: &Strings) {
    let block = Block::default()
        .title(Line::from(vec![
            Span::styled(s.timeline_prefix(), Style::default().fg(MUTED)),
            Span::styled("■", Style::default().fg(GREEN)),
            Span::styled(s.timeline_online(), Style::default().fg(MUTED)),
            Span::styled("▓", Style::default().fg(AMBER)),
            Span::styled(s.timeline_stall(), Style::default().fg(MUTED)),
            Span::styled("■", Style::default().fg(RED)),
            Span::styled(s.timeline_drop(), Style::default().fg(MUTED)),
        ]))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(MUTED));

    let inner_width = area.width.saturating_sub(2) as usize;
    let len = monitor.timeline.len();
    let skip = len.saturating_sub(inner_width);

    let mut spans: Vec<Span> = Vec::with_capacity(inner_width);
    let pad = inner_width.saturating_sub(len.min(inner_width));
    if pad > 0 {
        spans.push(Span::styled("·".repeat(pad), Style::default().fg(BADGE_BG)));
    }

    for st in monitor.timeline.iter().skip(skip) {
        let (ch, color) = match st {
            ConnectionState::Online => ("█", GREEN),
            ConnectionState::Degraded => ("▓", AMBER),
            ConnectionState::Offline => ("█", RED),
            ConnectionState::Initializing => ("░", MUTED),
        };
        spans.push(Span::styled(ch, Style::default().fg(color)));
    }

    frame.render_widget(Paragraph::new(Line::from(spans)).block(block), area);
}

fn render_outages_table(
    frame: &mut Frame,
    area: Rect,
    monitor: &MonitorState,
    scroll_offset: usize,
    title: &str,
    s: &Strings,
) {
    let block = Block::default()
        .title(Span::styled(
            title,
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(match monitor.active_outage.as_ref() {
            Some(o) if o.cause.is_stall() => AMBER,
            Some(_) => RED,
            None => MUTED,
        }));

    let outages = monitor.all_outages_newest_first();
    if outages.is_empty() {
        let msg = Paragraph::new(Line::from(vec![
            Span::styled("● ", Style::default().fg(GREEN)),
            Span::styled(
                s.no_incidents_msg(monitor.config.stall_ms),
                Style::default().fg(MUTED),
            ),
        ]))
        .alignment(Alignment::Center)
        .block(block);
        frame.render_widget(msg, area);
        return;
    }

    let hdrs = s.table_headers();
    let header = Row::new(hdrs.into_iter().map(Cell::from).collect::<Vec<_>>())
        .style(Style::default().fg(CYAN).add_modifier(Modifier::BOLD));

    let visible_rows = area.height.saturating_sub(4) as usize;
    let max_offset = outages.len().saturating_sub(visible_rows.max(1));
    let offset = scroll_offset.min(max_offset);

    let rows: Vec<Row> = outages
        .iter()
        .skip(offset)
        .map(|o| {
            let is_active = o.end_time.is_none();
            let is_stall = o.cause.is_stall();
            let accent = if is_stall { AMBER } else { RED };
            let end_str = o
                .end_time
                .map(|t| t.format("%H:%M:%S").to_string())
                .unwrap_or_else(|| s.ongoing_label().into());
            let row_style = if is_active {
                Style::default().fg(accent).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(TEXT)
            };
            Row::new(vec![
                Cell::from(format!("#{}", o.id)),
                Cell::from(s.cause_kind_tag(o.cause))
                    .style(Style::default().fg(accent).add_modifier(Modifier::BOLD)),
                Cell::from(o.start_time.format("%H:%M:%S").to_string()),
                Cell::from(end_str),
                Cell::from(s.format_duration(o.duration_secs)),
                Cell::from(s.cause_label(o.cause)).style(Style::default().fg(accent)),
                Cell::from(o.details.clone()).style(Style::default().fg(MUTED)),
            ])
            .style(row_style)
        })
        .collect();

    let table = Table::new(
        rows,
        [
            Constraint::Length(4),
            Constraint::Length(8),
            Constraint::Length(9),
            Constraint::Length(12),
            Constraint::Length(8),
            Constraint::Length(28),
            Constraint::Min(24),
        ],
    )
    .header(header)
    .block(block);

    frame.render_widget(table, area);
}

fn render_report_tab(
    frame: &mut Frame,
    area: Rect,
    monitor: &MonitorState,
    ui: &UiState,
    s: &Strings,
) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4),
            Constraint::Length(12),
            Constraint::Min(8),
        ])
        .split(area);

    render_health_panel(frame, rows[0], monitor, s);

    let top = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
        .split(rows[1]);

    // Left: Root cause breakdown
    let breakdown = monitor.cause_breakdown();
    let hard_cnt = monitor.hard_outage_count();
    let stall_cnt = monitor.stall_count();
    let mut cause_lines = vec![
        Line::from(vec![
            Span::styled(s.report_hard_drops(), Style::default().fg(MUTED)),
            Span::styled(
                format!("{hard_cnt}"),
                Style::default()
                    .fg(if hard_cnt > 0 { RED } else { GREEN })
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(s.report_stalls(), Style::default().fg(MUTED)),
            Span::styled(
                format!("{stall_cnt}"),
                Style::default()
                    .fg(if stall_cnt > 0 { AMBER } else { GREEN })
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(s.report_total_impact(), Style::default().fg(MUTED)),
            Span::styled(
                s.format_duration(monitor.total_downtime_secs()),
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
    ];

    if breakdown.is_empty() {
        cause_lines.push(Line::from(Span::styled(
            s.report_no_incidents(),
            Style::default().fg(GREEN),
        )));
    } else {
        for (cause, count, dur) in breakdown {
            let dot_color = if cause.is_stall() { AMBER } else { RED };
            cause_lines.push(Line::from(vec![
                Span::styled(
                    format!("[{}] ", s.cause_kind_tag(cause)),
                    Style::default().fg(dot_color).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("{:<27}", s.cause_label(cause)),
                    Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(" {:>2}x ({})", count, s.format_duration(dur)),
                    Style::default().fg(dot_color),
                ),
            ]));
            cause_lines.push(Line::from(Span::styled(
                format!("  ↳ {}", s.cause_hint(cause)),
                Style::default().fg(MUTED),
            )));
        }
    }

    let cause_block = Block::default()
        .title(Span::styled(
            s.report_cause_title(),
            Style::default().fg(CYAN).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(MUTED));

    frame.render_widget(
        Paragraph::new(cause_lines)
            .wrap(Wrap { trim: true })
            .block(cause_block),
        top[0],
    );

    // Right: Hardware & Linux diagnostics
    let mut diag_lines = vec![
        Line::from(vec![
            Span::styled(s.diag_iface(), Style::default().fg(MUTED)),
            Span::styled(
                &monitor.iface.name,
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(s.diag_driver(), Style::default().fg(MUTED)),
            Span::styled(
                monitor.iface.driver.as_deref().unwrap_or("-"),
                Style::default().fg(CYAN),
            ),
            Span::styled(s.diag_state(), Style::default().fg(MUTED)),
            Span::styled(
                &monitor.iface.operstate,
                Style::default().fg(if monitor.iface.carrier { GREEN } else { RED }),
            ),
            Span::styled("  GW: ", Style::default().fg(MUTED)),
            Span::styled(
                monitor.iface.gateway.as_deref().unwrap_or("-"),
                Style::default().fg(PURPLE),
            ),
        ]),
        Line::from(vec![
            Span::styled(s.diag_link_flaps(), Style::default().fg(MUTED)),
            Span::styled(
                format!(
                    "+{} ({} {})",
                    monitor.session_carrier_flaps,
                    s.diag_total(),
                    monitor.iface.carrier_changes
                ),
                Style::default().fg(if monitor.session_carrier_flaps > 0 {
                    AMBER
                } else {
                    GREEN
                }),
            ),
        ]),
        Line::from(vec![
            Span::styled(s.diag_nic_drops(), Style::default().fg(MUTED)),
            Span::styled(
                format!(
                    "RX drop={} err={} | TX drop={} err={}",
                    monitor.iface.rx_dropped,
                    monitor.iface.rx_errors,
                    monitor.iface.tx_dropped,
                    monitor.iface.tx_errors
                ),
                Style::default().fg(TEXT),
            ),
        ]),
    ];

    if let Some(ref wifi) = monitor.iface.wifi {
        diag_lines.push(Line::from(vec![
            Span::styled("Wi-Fi: ", Style::default().fg(MUTED)),
            Span::styled(
                format!(
                    "SSID={} | {} dBm | {} MHz | {}",
                    wifi.ssid.as_deref().unwrap_or("-"),
                    wifi.signal_dbm
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "-".into()),
                    wifi.freq_mhz
                        .map(|f| f.to_string())
                        .unwrap_or_else(|| "-".into()),
                    wifi.tx_bitrate.as_deref().unwrap_or("-")
                ),
                Style::default().fg(CYAN),
            ),
        ]));
        if let Some(ps_on) = wifi.power_save {
            diag_lines.push(Line::from(vec![
                Span::styled(s.diag_power_save(), Style::default().fg(MUTED)),
                Span::styled(
                    if ps_on {
                        s.diag_power_save_on_warn()
                    } else {
                        s.diag_power_save_off()
                    },
                    Style::default()
                        .fg(if ps_on { AMBER } else { GREEN })
                        .add_modifier(Modifier::BOLD),
                ),
            ]));
        }
    }

    diag_lines.push(Line::from(vec![
        Span::styled(s.diag_log_file(), Style::default().fg(MUTED)),
        Span::styled(
            monitor.log_path.display().to_string(),
            Style::default().fg(BLUE),
        ),
    ]));
    diag_lines.push(Line::from(Span::styled(
        s.diag_export_tip(),
        Style::default().fg(MUTED),
    )));

    let diag_block = Block::default()
        .title(Span::styled(
            s.report_diag_title(),
            Style::default().fg(CYAN).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(MUTED));

    frame.render_widget(
        Paragraph::new(diag_lines)
            .wrap(Wrap { trim: true })
            .block(diag_block),
        top[1],
    );

    render_outages_table(
        frame,
        rows[2],
        monitor,
        ui.scroll_offset,
        s.all_incidents_title(),
        s,
    );
}

fn render_logs_tab(
    frame: &mut Frame,
    area: Rect,
    monitor: &MonitorState,
    ui: &UiState,
    s: &Strings,
) {
    let block = Block::default()
        .title(Span::styled(
            s.logs_title(monitor.logs.len()),
            Style::default().fg(CYAN).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(MUTED));

    let total = monitor.logs.len();
    let visible = area.height.saturating_sub(2) as usize;
    let max_offset = total.saturating_sub(visible.max(1));
    let offset = ui.scroll_offset.min(max_offset);

    let items: Vec<ListItem> = monitor
        .logs
        .iter()
        .rev()
        .skip(offset)
        .map(|entry| {
            let color = match entry.severity {
                LogSeverity::Info => CYAN,
                LogSeverity::Warn => AMBER,
                LogSeverity::Error => RED,
                LogSeverity::Recovery => GREEN,
            };
            let tag = s.severity_tag(entry.severity);
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("{} ", entry.timestamp.format("%H:%M:%S")),
                    Style::default().fg(MUTED),
                ),
                Span::styled(
                    format!("[{tag}] "),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                ),
                Span::styled(&entry.message, Style::default().fg(TEXT)),
            ]))
        })
        .collect();

    frame.render_widget(List::new(items).block(block), area);
}

fn render_dns_tab(frame: &mut Frame, area: Rect, dns: &DnsManagerState, s: &Strings) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(4), Constraint::Min(10)])
        .split(area);

    // Top summary bar
    let conn_str = match (&dns.system.connection_name, &dns.system.device_name) {
        (Some(c), Some(d)) => format!("{c} ({d})"),
        (Some(c), None) => c.clone(),
        _ => "-".to_string(),
    };
    let active_dns = dns.active_provider_label();
    let fastest_str = match dns.fastest_preset() {
        Some((e, ms)) => format!("★ {} ({ms:.1} ms)", e.name),
        None if dns.benchmarking => s.dns_testing().to_string(),
        None => "-".to_string(),
    };

    let summary_lines = vec![
        Line::from(vec![
            Span::styled(s.dns_conn_label(), Style::default().fg(MUTED)),
            Span::styled(conn_str, Style::default().fg(TEXT).add_modifier(Modifier::BOLD)),
            Span::styled("  │  ", Style::default().fg(MUTED)),
            Span::styled(s.dns_active_label(), Style::default().fg(MUTED)),
            Span::styled(active_dns, Style::default().fg(GREEN).add_modifier(Modifier::BOLD)),
            Span::styled("  │  ", Style::default().fg(MUTED)),
            Span::styled(s.dns_fastest_label(), Style::default().fg(MUTED)),
            Span::styled(fastest_str, Style::default().fg(CYAN).add_modifier(Modifier::BOLD)),
        ]),
        Line::from(Span::styled(s.dns_hint_line(), Style::default().fg(MUTED))),
    ];

    let summary_block = Block::default()
        .title(Span::styled(
            s.dns_summary_title(),
            Style::default().fg(CYAN).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if dns.applying { AMBER } else { CYAN }));

    frame.render_widget(
        Paragraph::new(summary_lines)
            .wrap(Wrap { trim: true })
            .block(summary_block),
        chunks[0],
    );

    // Provider table
    let ordered = dns.ordered_indices();
    let fastest_id = dns.fastest_preset().map(|(e, _)| e.id);
    let hdrs = s.dns_headers();
    let header = Row::new(hdrs.into_iter().map(Cell::from).collect::<Vec<_>>())
        .style(Style::default().fg(CYAN).add_modifier(Modifier::BOLD));

    let rows: Vec<Row> = ordered
        .iter()
        .map(|&idx| {
            let entry = &dns.entries[idx];
            let is_active = dns.system.matches_entry(entry);
            let is_fastest = fastest_id == Some(entry.id);

            let state_cell = if is_active {
                Cell::from(s.dns_badge_active())
                    .style(Style::default().fg(GREEN).add_modifier(Modifier::BOLD))
            } else if is_fastest {
                Cell::from(s.dns_badge_fastest())
                    .style(Style::default().fg(CYAN).add_modifier(Modifier::BOLD))
            } else {
                Cell::from("")
            };

            let (avg_cell, bar_cell, min_cell, loss_cell) = if entry.testing {
                (
                    Cell::from(s.dns_testing()).style(Style::default().fg(CYAN)),
                    Cell::from("··········").style(Style::default().fg(MUTED)),
                    Cell::from("-").style(Style::default().fg(MUTED)),
                    Cell::from("-").style(Style::default().fg(MUTED)),
                )
            } else if entry.sent == 0 {
                (
                    Cell::from("-").style(Style::default().fg(MUTED)),
                    Cell::from("").style(Style::default().fg(MUTED)),
                    Cell::from("-").style(Style::default().fg(MUTED)),
                    Cell::from("-").style(Style::default().fg(MUTED)),
                )
            } else if let Some(avg) = entry.avg_ms {
                let lat_color = if avg < 25.0 {
                    GREEN
                } else if avg < 75.0 {
                    AMBER
                } else {
                    RED
                };
                // Visual speed bar (faster = more filled blocks, max 10 blocks)
                let filled = ((10.0 - (avg / 15.0)).round() as usize).clamp(1, 10);
                let bar = format!("{}{}", "█".repeat(filled), "░".repeat(10 - filled));
                let min_txt = entry
                    .min_ms
                    .map(|m| format!("{m:.1} ms"))
                    .unwrap_or_else(|| "-".into());
                let loss = entry.loss_percent();
                let loss_color = if loss == 0.0 {
                    GREEN
                } else if loss < 50.0 {
                    AMBER
                } else {
                    RED
                };
                (
                    Cell::from(format!("{avg:.1} ms"))
                        .style(Style::default().fg(lat_color).add_modifier(Modifier::BOLD)),
                    Cell::from(bar).style(Style::default().fg(lat_color)),
                    Cell::from(min_txt).style(Style::default().fg(TEXT)),
                    Cell::from(format!("{loss:.0}%")).style(Style::default().fg(loss_color)),
                )
            } else {
                (
                    Cell::from(s.dns_timeout())
                        .style(Style::default().fg(RED).add_modifier(Modifier::BOLD)),
                    Cell::from("░░░░░░░░░░").style(Style::default().fg(RED)),
                    Cell::from("-").style(Style::default().fg(MUTED)),
                    Cell::from("100%").style(Style::default().fg(RED)),
                )
            };

            let name_style = if is_active {
                Style::default().fg(GREEN).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(TEXT)
            };

            Row::new(vec![
                state_cell,
                Cell::from(entry.name).style(name_style),
                Cell::from(entry.servers_display(&dns.system.effective_dns))
                    .style(Style::default().fg(MUTED)),
                avg_cell,
                bar_cell,
                min_cell,
                loss_cell,
            ])
        })
        .collect();

    let table_block = Block::default()
        .title(Span::styled(
            s.dns_table_title(dns.sort_by_latency, dns.benchmarking),
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(MUTED));

    let table = Table::new(
        rows,
        [
            Constraint::Length(10),
            Constraint::Min(30),
            Constraint::Length(30),
            Constraint::Length(11),
            Constraint::Length(12),
            Constraint::Length(10),
            Constraint::Length(6),
        ],
    )
    .header(header)
    .block(table_block)
    .row_highlight_style(
        Style::default()
            .bg(Color::Rgb(38, 46, 68))
            .add_modifier(Modifier::BOLD),
    )
    .highlight_symbol("▶ ");

    let mut state = TableState::default();
    if !ordered.is_empty() {
        state.select(Some(dns.selected_idx.min(ordered.len() - 1)));
    }
    frame.render_stateful_widget(table, chunks[1], &mut state);
}

fn render_custom_dns_modal(frame: &mut Frame, area: Rect, dns: &DnsManagerState, s: &Strings) {
    let popup_w = area.width.min(72).max(40);
    let popup_h = 8u16.min(area.height);
    let x = area.x + area.width.saturating_sub(popup_w) / 2;
    let y = area.y + area.height.saturating_sub(popup_h) / 2;
    let popup = Rect::new(x, y, popup_w, popup_h);

    frame.render_widget(Clear, popup);

    let mut lines = vec![
        Line::from(Span::styled(s.custom_dns_prompt(), Style::default().fg(TEXT))),
        Line::from(""),
        Line::from(vec![
            Span::styled(" > ", Style::default().fg(CYAN).add_modifier(Modifier::BOLD)),
            Span::styled(
                format!("{}▏", dns.custom_input),
                Style::default()
                    .fg(Color::White)
                    .bg(BADGE_BG)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
    ];

    if let Some(ref err) = dns.custom_error {
        lines.push(Line::from(Span::styled(err.as_str(), Style::default().fg(RED))));
    } else {
        lines.push(Line::from(""));
    }

    lines.push(Line::from(Span::styled(
        s.custom_dns_footer(),
        Style::default().fg(MUTED),
    )));

    let block = Block::default()
        .title(Span::styled(
            s.custom_dns_title(),
            Style::default().fg(CYAN).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(CYAN));

    frame.render_widget(
        Paragraph::new(lines).wrap(Wrap { trim: true }).block(block),
        popup,
    );
}

fn render_footer(
    frame: &mut Frame,
    area: Rect,
    monitor: &MonitorState,
    ui: &UiState,
    s: &Strings,
) {
    if let Some(toast) = monitor.current_toast() {
        let line = Line::from(vec![
            Span::styled(
                " ✓ ",
                Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
            ),
            Span::styled(toast, Style::default().fg(GREEN)),
        ]);
        frame.render_widget(Paragraph::new(line), area);
        return;
    }

    let mut spans = Vec::new();
    for (key, desc, highlight) in s.footer_help(monitor.notify_enabled, ui.tab == ActiveTab::Dns) {
        spans.push(Span::styled(key, Style::default().fg(CYAN)));
        spans.push(Span::styled(
            desc,
            Style::default().fg(if highlight { GREEN } else { MUTED }),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn truncate(s: &str, max_chars: usize) -> String {
    if max_chars < 4 {
        return String::new();
    }
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::i18n::Lang;
    use crate::network::{InterfaceSnapshot, ProbeOutcome, TickSample, WifiInfo};
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn renders_all_tabs_in_en_and_tr_without_clipping() {
        for lang in [Lang::En, Lang::Tr] {
            let cfg = Config {
                lang,
                target: "cloudflare.com".into(),
                port: 443,
                interval_ms: 1000,
                timeout_ms: 1500,
                high_latency_ms: 150.0,
                stall_ms: 400.0,
                primary_ping: "1.1.1.1".into(),
                secondary_ping: "8.8.8.8".into(),
                interface: None,
                log: Some(std::env::temp_dir().join("netwatch_ui_test.jsonl")),
                notify: false,
            };
            let mut monitor = MonitorState::new(cfg);
            monitor.ingest(TickSample {
                iface: InterfaceSnapshot {
                    name: "wlan0".into(),
                    driver: Some("ath12k_wifi7_pci".into()),
                    is_wireless: true,
                    operstate: "up".into(),
                    carrier: true,
                    gateway: Some("192.168.1.1".into()),
                    wifi: Some(WifiInfo {
                        ssid: Some("HomeWiFi-5G".into()),
                        signal_dbm: Some(-49),
                        link_quality: Some(61),
                        freq_mhz: Some(5320),
                        tx_bitrate: Some("1441.3 MBit/s".into()),
                        power_save: Some(false),
                    }),
                    ..Default::default()
                },
                gateway: ProbeOutcome::success(1.8),
                primary_wan: ProbeOutcome::success(12.4),
                secondary_wan: ProbeOutcome::success(15.2),
                dns: ProbeOutcome::success(8.9),
                target_tcp: ProbeOutcome::success(23.1),
                resolved_ip: Some("104.16.132.229".into()),
            });

            let expected_last_tab = "4:DNS";
            let dns_state = DnsManagerState::default();

            for (w, h) in [(140, 36), (80, 24)] {
                for tab in [
                    ActiveTab::Dashboard,
                    ActiveTab::Report,
                    ActiveTab::Logs,
                    ActiveTab::Dns,
                ] {
                    let backend = TestBackend::new(w, h);
                    let mut terminal = Terminal::new(backend).unwrap();
                    let ui_state = UiState {
                        tab,
                        scroll_offset: 0,
                    };
                    terminal
                        .draw(|f| render(f, &monitor, &dns_state, &ui_state))
                        .unwrap();
                    if w >= 120 {
                        let buf = terminal.backend().buffer();
                        let header_row: String = (0..w).map(|x| buf[(x, 1)].symbol()).collect();
                        assert!(
                            header_row.contains(expected_last_tab),
                            "Header clipped {expected_last_tab}: {header_row}"
                        );
                    }
                }
            }
        }
    }
}
