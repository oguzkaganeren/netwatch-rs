mod config;
mod dns;
mod i18n;
mod monitor;
mod network;
mod ui;

use anyhow::Result;
use clap::Parser;
use config::Config;
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use dns::{
    DnsApplyResult, DnsBenchUpdate, DnsKind, DnsManagerState, SystemDnsState, apply_system_dns,
    benchmark_dns_server, detect_system_dns, parse_custom_dns_ips,
};
use monitor::{LogSeverity, MonitorState};
use network::{TickSample, WifiInfo, fetch_iw_details, read_interface_snapshot, run_probe_tick};
use ratatui::{Terminal, backend::CrosstermBackend};
use std::{
    io,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::mpsc;
use ui::{ActiveTab, UiState};

enum DnsMsg {
    SystemState(SystemDnsState),
    BenchUpdate(DnsBenchUpdate),
    BenchDone,
    ApplyResult(DnsApplyResult),
}

fn setup_terminal() -> Result<Terminal<CrosstermBackend<io::Stdout>>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let terminal = Terminal::new(backend)?;
    Ok(terminal)
}

fn restore_terminal() {
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), LeaveAlternateScreen);
}

fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        prev(info);
    }));
}

fn spawn_dns_benchmark(
    dns_state: &mut DnsManagerState,
    dns_tx: &mpsc::Sender<DnsMsg>,
    iface_hint: Option<String>,
    query_domain: String,
    timeout_ms: u64,
) {
    if dns_state.benchmarking {
        return;
    }
    dns_state.benchmarking = true;
    dns_state.has_benchmarked = true;

    let dhcp_ips = dns_state.system.effective_dns.clone();
    let mut targets = Vec::new();
    for entry in &mut dns_state.entries {
        if let Some(ip) = entry.primary_ip(&dhcp_ips) {
            entry.testing = true;
            targets.push((entry.id, ip));
        } else {
            entry.testing = false;
        }
    }

    let tx = dns_tx.clone();
    tokio::spawn(async move {
        let sys = detect_system_dns(iface_hint.as_deref()).await;
        let dhcp_now = sys.effective_dns.clone();
        let _ = tx.send(DnsMsg::SystemState(sys)).await;

        // If DHCP IP wasn't known before detection, include it now
        if !targets.iter().any(|(id, _)| *id == "dhcp") {
            if let Some(ip) = dhcp_now.first().and_then(|s| s.parse().ok()) {
                targets.push(("dhcp", ip));
            }
        }

        let mut handles = Vec::with_capacity(targets.len());
        for (id, ip) in targets {
            let tx_inner = tx.clone();
            let dom = query_domain.clone();
            handles.push(tokio::spawn(async move {
                let upd = benchmark_dns_server(id, ip, &dom, 3, timeout_ms.min(1200)).await;
                let _ = tx_inner.send(DnsMsg::BenchUpdate(upd)).await;
            }));
        }

        for h in handles {
            let _ = h.await;
        }
        let _ = tx.send(DnsMsg::BenchDone).await;
    });
}

fn spawn_dns_apply(
    dns_state: &mut DnsManagerState,
    monitor: &mut MonitorState,
    dns_tx: &mpsc::Sender<DnsMsg>,
    iface_hint: Option<String>,
    provider_name: String,
    servers: Option<Vec<String>>,
) {
    if dns_state.applying {
        return;
    }
    dns_state.applying = true;
    let msg = monitor.strings().dns_applying_toast(&provider_name);
    monitor.set_toast(msg);

    let tx = dns_tx.clone();
    tokio::spawn(async move {
        let res = apply_system_dns(iface_hint.as_deref(), provider_name, servers).await;
        let _ = tx.send(DnsMsg::ApplyResult(res)).await;
    });
}

#[tokio::main]
async fn main() -> Result<()> {
    let config = Config::parse();
    install_panic_hook();

    let mut terminal = setup_terminal()?;
    let run_result = run_app(&mut terminal, config).await;

    restore_terminal();
    terminal.show_cursor()?;

    run_result
}

async fn run_app(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    config: Config,
) -> Result<()> {
    let mut monitor = MonitorState::new(config.clone());
    let mut dns_state = DnsManagerState::default();
    let mut ui_state = UiState::default();

    let paused_flag = Arc::new(AtomicBool::new(false));
    let shutdown_flag = Arc::new(AtomicBool::new(false));
    let force_refresh_flag = Arc::new(AtomicBool::new(false));

    let (dns_tx, mut dns_rx) = mpsc::channel::<DnsMsg>(64);
    {
        let tx = dns_tx.clone();
        let pref = config.interface.clone();
        tokio::spawn(async move {
            let sys = detect_system_dns(pref.as_deref()).await;
            let _ = tx.send(DnsMsg::SystemState(sys)).await;
        });
    }

    // Background network probe worker
    let (sample_tx, mut sample_rx) = mpsc::channel::<TickSample>(16);
    {
        let cfg = config.clone();
        let paused = Arc::clone(&paused_flag);
        let shutdown = Arc::clone(&shutdown_flag);
        let force_refresh = Arc::clone(&force_refresh_flag);
        tokio::spawn(async move {
            let mut last_known_addrs: Vec<SocketAddr> = Vec::new();
            let mut cached_wifi: Option<WifiInfo> = None;
            let mut tick_count: u64 = 0;

            let mut interval =
                tokio::time::interval(Duration::from_millis(cfg.interval_ms.max(250)));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                interval.tick().await;
                if shutdown.load(Ordering::Relaxed) {
                    break;
                }
                if paused.load(Ordering::Relaxed) {
                    continue;
                }

                // Refresh Wi-Fi details every 5 ticks or immediately after a session reset
                let forced = force_refresh.swap(false, Ordering::Relaxed);
                if forced {
                    last_known_addrs.clear();
                }
                if forced || tick_count % 5 == 0 {
                    let snap =
                        read_interface_snapshot(cfg.interface.as_deref(), cached_wifi.as_ref());
                    if snap.is_wireless {
                        if let Some(info) = fetch_iw_details(&snap.name).await {
                            cached_wifi = Some(info);
                        }
                    } else {
                        cached_wifi = None;
                    }
                }
                tick_count = tick_count.wrapping_add(1);

                let (sample, resolved) = run_probe_tick(
                    cfg.interface.as_deref(),
                    cached_wifi.as_ref(),
                    &cfg.primary_ping,
                    &cfg.secondary_ping,
                    &cfg.target,
                    cfg.port,
                    cfg.timeout_ms,
                    &last_known_addrs,
                )
                .await;

                if !resolved.is_empty() {
                    last_known_addrs = resolved;
                }

                if sample_tx.send(sample).await.is_err() {
                    break;
                }
            }
        });
    }

    // Dedicated keyboard/terminal event reader thread
    let (event_tx, mut event_rx) = mpsc::unbounded_channel::<Event>();
    {
        let shutdown = Arc::clone(&shutdown_flag);
        std::thread::spawn(move || {
            while !shutdown.load(Ordering::Relaxed) {
                if event::poll(Duration::from_millis(100)).unwrap_or(false) {
                    if let Ok(ev) = event::read() {
                        if event_tx.send(ev).is_err() {
                            break;
                        }
                    }
                }
            }
        });
    }

    let mut ui_refresh = tokio::time::interval(Duration::from_millis(250));
    ui_refresh.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        terminal.draw(|f| ui::render(f, &monitor, &dns_state, &ui_state))?;

        tokio::select! {
            Some(sample) = sample_rx.recv() => {
                monitor.ingest(sample);
            }
            Some(msg) = dns_rx.recv() => {
                match msg {
                    DnsMsg::SystemState(sys) => {
                        dns_state.apply_system_state(sys);
                    }
                    DnsMsg::BenchUpdate(upd) => {
                        dns_state.apply_bench_update(upd);
                    }
                    DnsMsg::BenchDone => {
                        dns_state.benchmarking = false;
                        for e in &mut dns_state.entries {
                            e.testing = false;
                        }
                    }
                    DnsMsg::ApplyResult(res) => {
                        dns_state.applying = false;
                        if let Some(sys) = res.system_state {
                            dns_state.apply_system_state(sys);
                        }
                        if res.success {
                            let msg = monitor.strings().dns_applied_toast(&res.message);
                            monitor.push_log(LogSeverity::Info, msg.clone());
                            monitor.set_toast(msg);
                        } else {
                            let msg = monitor.strings().dns_apply_failed_toast(&res.message);
                            monitor.push_log(LogSeverity::Warn, msg.clone());
                            monitor.set_toast(msg);
                        }
                    }
                }
            }
            Some(ev) = event_rx.recv() => {
                if let Event::Key(key) = ev {
                    if key.kind != KeyEventKind::Press {
                        continue;
                    }
                    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                        break;
                    }

                    // Handle Custom DNS input modal when open
                    if ui_state.tab == ActiveTab::Dns && dns_state.custom_modal_open {
                        match key.code {
                            KeyCode::Esc => {
                                dns_state.custom_modal_open = false;
                                dns_state.custom_error = None;
                            }
                            KeyCode::Backspace => {
                                dns_state.custom_input.pop();
                                dns_state.custom_error = None;
                            }
                            KeyCode::Enter => {
                                match parse_custom_dns_ips(&dns_state.custom_input) {
                                    Ok(ips) => {
                                        if let Some(c) = dns_state.entries.iter_mut().find(|e| e.id == "custom") {
                                            c.custom_servers = ips.clone();
                                        }
                                        dns_state.custom_modal_open = false;
                                        dns_state.custom_error = None;
                                        let iface_hint = config
                                            .interface
                                            .clone()
                                            .or_else(|| (!monitor.iface.name.is_empty()).then(|| monitor.iface.name.clone()));
                                        spawn_dns_apply(
                                            &mut dns_state,
                                            &mut monitor,
                                            &dns_tx,
                                            iface_hint,
                                            "Custom".to_string(),
                                            Some(ips.clone()),
                                        );
                                        if let Some(ip) = ips.first().and_then(|s| s.parse().ok()) {
                                            let tx = dns_tx.clone();
                                            let dom = config.target.clone();
                                            let tmo = config.timeout_ms.min(1200);
                                            tokio::spawn(async move {
                                                let upd = benchmark_dns_server("custom", ip, &dom, 3, tmo).await;
                                                let _ = tx.send(DnsMsg::BenchUpdate(upd)).await;
                                            });
                                        }
                                    }
                                    Err(err) => {
                                        dns_state.custom_error = Some(err);
                                    }
                                }
                            }
                            KeyCode::Char(c)
                                if (c.is_ascii_digit() || c == '.' || c == ',' || c == ' ')
                                    && dns_state.custom_input.len() < 48 =>
                            {
                                dns_state.custom_input.push(c);
                                dns_state.custom_error = None;
                            }
                            _ => {}
                        }
                        continue;
                    }

                    let prev_tab = ui_state.tab;
                    match key.code {
                        KeyCode::Char('q') | KeyCode::Esc => break,
                        KeyCode::Tab => {
                            ui_state.tab = ui_state.tab.next();
                            ui_state.scroll_offset = 0;
                        }
                        KeyCode::Char('1') => {
                            ui_state.tab = ActiveTab::Dashboard;
                            ui_state.scroll_offset = 0;
                        }
                        KeyCode::Char('2') => {
                            ui_state.tab = ActiveTab::Report;
                            ui_state.scroll_offset = 0;
                        }
                        KeyCode::Char('3') => {
                            ui_state.tab = ActiveTab::Logs;
                            ui_state.scroll_offset = 0;
                        }
                        KeyCode::Char('4') => {
                            ui_state.tab = ActiveTab::Dns;
                            ui_state.scroll_offset = 0;
                        }
                        KeyCode::Up | KeyCode::Char('k') => {
                            if ui_state.tab == ActiveTab::Dns {
                                dns_state.selected_idx = dns_state.selected_idx.saturating_sub(1);
                            } else {
                                ui_state.scroll_offset = ui_state.scroll_offset.saturating_sub(1);
                            }
                        }
                        KeyCode::Down | KeyCode::Char('j') => {
                            if ui_state.tab == ActiveTab::Dns {
                                let max_idx = dns_state.entries.len().saturating_sub(1);
                                dns_state.selected_idx = (dns_state.selected_idx + 1).min(max_idx);
                            } else {
                                ui_state.scroll_offset = ui_state.scroll_offset.saturating_add(1);
                            }
                        }
                        KeyCode::PageUp => {
                            if ui_state.tab == ActiveTab::Dns {
                                dns_state.selected_idx = dns_state.selected_idx.saturating_sub(6);
                            } else {
                                ui_state.scroll_offset = ui_state.scroll_offset.saturating_sub(10);
                            }
                        }
                        KeyCode::PageDown => {
                            if ui_state.tab == ActiveTab::Dns {
                                let max_idx = dns_state.entries.len().saturating_sub(1);
                                dns_state.selected_idx = (dns_state.selected_idx + 6).min(max_idx);
                            } else {
                                ui_state.scroll_offset = ui_state.scroll_offset.saturating_add(10);
                            }
                        }
                        KeyCode::Home => {
                            if ui_state.tab == ActiveTab::Dns {
                                dns_state.selected_idx = 0;
                            } else {
                                ui_state.scroll_offset = 0;
                            }
                        }
                        KeyCode::Enter if ui_state.tab == ActiveTab::Dns => {
                            if let Some(entry) = dns_state.selected_entry().cloned() {
                                let iface_hint = config
                                    .interface
                                    .clone()
                                    .or_else(|| (!monitor.iface.name.is_empty()).then(|| monitor.iface.name.clone()));
                                match entry.kind {
                                    DnsKind::Custom => {
                                        dns_state.custom_input = entry.custom_servers.join(", ");
                                        dns_state.custom_error = None;
                                        dns_state.custom_modal_open = true;
                                    }
                                    DnsKind::Dhcp => {
                                        spawn_dns_apply(
                                            &mut dns_state,
                                            &mut monitor,
                                            &dns_tx,
                                            iface_hint,
                                            entry.name.to_string(),
                                            None,
                                        );
                                    }
                                    DnsKind::Preset { primary, secondary } => {
                                        spawn_dns_apply(
                                            &mut dns_state,
                                            &mut monitor,
                                            &dns_tx,
                                            iface_hint,
                                            entry.name.to_string(),
                                            Some(vec![primary.to_string(), secondary.to_string()]),
                                        );
                                    }
                                }
                            }
                        }
                        KeyCode::Char('r') if ui_state.tab == ActiveTab::Dns => {
                            let iface_hint = config
                                .interface
                                .clone()
                                .or_else(|| (!monitor.iface.name.is_empty()).then(|| monitor.iface.name.clone()));
                            let msg = monitor.strings().dns_bench_started_toast().to_string();
                            monitor.set_toast(msg);
                            spawn_dns_benchmark(
                                &mut dns_state,
                                &dns_tx,
                                iface_hint,
                                config.target.clone(),
                                config.timeout_ms,
                            );
                        }
                        KeyCode::Char('r') | KeyCode::Char('c') | KeyCode::Char('R') => {
                            monitor.reset_session();
                            dns_state.reset_benchmarks();
                            ui_state.scroll_offset = 0;
                            force_refresh_flag.store(true, Ordering::Relaxed);

                            let tx = dns_tx.clone();
                            let pref = config.interface.clone();
                            tokio::spawn(async move {
                                let sys = detect_system_dns(pref.as_deref()).await;
                                let _ = tx.send(DnsMsg::SystemState(sys)).await;
                            });
                        }
                        KeyCode::Char('s') if ui_state.tab == ActiveTab::Dns => {
                            dns_state.sort_by_latency = !dns_state.sort_by_latency;
                            dns_state.selected_idx = 0;
                        }
                        KeyCode::Char('l') => {
                            monitor.toggle_lang();
                        }
                        KeyCode::Char('p') if ui_state.tab != ActiveTab::Dns => {
                            monitor.paused = !monitor.paused;
                            paused_flag.store(monitor.paused, Ordering::Relaxed);
                            let msg = monitor.strings().toast_paused(monitor.paused).to_string();
                            monitor.push_log(LogSeverity::Info, msg.clone());
                            monitor.set_toast(msg);
                        }
                        KeyCode::Char('n') if ui_state.tab != ActiveTab::Dns => {
                            monitor.notify_enabled = !monitor.notify_enabled;
                            let msg = monitor
                                .strings()
                                .toast_notify(monitor.notify_enabled)
                                .to_string();
                            monitor.set_toast(msg);
                        }
                        KeyCode::Char('e') if ui_state.tab != ActiveTab::Dns => {
                            let dir = std::env::current_dir().unwrap_or_else(|_| ".".into());
                            let s = monitor.strings();
                            match monitor.export_markdown_report(&dir) {
                                Ok(path) => {
                                    let msg = s.toast_report_saved(&path.display().to_string());
                                    monitor.push_log(LogSeverity::Info, msg.clone());
                                    monitor.set_toast(msg);
                                }
                                Err(e) => {
                                    monitor.set_toast(s.toast_report_err(&e.to_string()));
                                }
                            }
                        }
                        _ => {}
                    }

                    // Auto-benchmark all DNS providers when entering the 4:DNS tab for the first time
                    if prev_tab != ActiveTab::Dns
                        && ui_state.tab == ActiveTab::Dns
                        && !dns_state.has_benchmarked
                    {
                        let iface_hint = config
                            .interface
                            .clone()
                            .or_else(|| (!monitor.iface.name.is_empty()).then(|| monitor.iface.name.clone()));
                        let msg = monitor.strings().dns_bench_started_toast().to_string();
                        monitor.set_toast(msg);
                        spawn_dns_benchmark(
                            &mut dns_state,
                            &dns_tx,
                            iface_hint,
                            config.target.clone(),
                            config.timeout_ms,
                        );
                    }
                }
            }
            _ = ui_refresh.tick() => {}
        }
    }

    shutdown_flag.store(true, Ordering::Relaxed);
    Ok(())
}
