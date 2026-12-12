use crate::config::Config;
use crate::i18n::{Lang, Strings};
use crate::network::{InterfaceSnapshot, ProbeOutcome, TickSample};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs::{OpenOptions, create_dir_all};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Instant;

pub const HISTORY_CAPACITY: usize = 240;
pub const MAX_ACTIVITY_LOGS: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionState {
    Initializing,
    Online,
    Degraded,
    Offline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OutageCause {
    LinkDown,
    GatewayUnreachable,
    WanOutage,
    DnsFailure,
    TargetUnreachable,
    LocalStall,
    WanStall,
    DnsStall,
    TargetStall,
}

impl OutageCause {
    pub fn is_stall(self) -> bool {
        matches!(
            self,
            Self::LocalStall | Self::WanStall | Self::DnsStall | Self::TargetStall
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthGrade {
    Starting,
    Excellent,
    Good,
    Fair,
    Poor,
}

#[derive(Debug, Clone)]
pub struct HealthSummary {
    pub grade: HealthGrade,
    pub score: u8,
    pub badge: String,
    pub headline: String,
    pub advice: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutageEvent {
    pub id: usize,
    pub start_time: DateTime<Local>,
    pub end_time: Option<DateTime<Local>>,
    pub duration_secs: f64,
    pub cause: OutageCause,
    pub peak_ms: Option<f64>,
    pub details: String,
    pub interface: String,
    pub failed_ticks: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogSeverity {
    Info,
    Warn,
    Error,
    Recovery,
}

#[derive(Debug, Clone)]
pub struct ActivityLogEntry {
    pub timestamp: DateTime<Local>,
    pub severity: LogSeverity,
    pub message: String,
}

#[derive(Debug, Clone, Default)]
pub struct ProbeStats {
    pub target: String,
    pub total_sent: u64,
    pub total_ok: u64,
    pub consecutive_failures: u64,
    pub last_ok: bool,
    pub last_ms: Option<f64>,
    pub last_error: Option<String>,
    pub min_ms: Option<f64>,
    pub max_ms: Option<f64>,
    pub sum_ms: f64,
    pub jitter_sum: f64,
    pub jitter_count: u64,
    prev_ok_ms: Option<f64>,
    pub history: VecDeque<Option<f64>>,
}

impl ProbeStats {
    pub fn new(target: impl Into<String>) -> Self {
        Self {
            target: target.into(),
            history: VecDeque::with_capacity(HISTORY_CAPACITY),
            ..Default::default()
        }
    }

    pub fn record(&mut self, outcome: &ProbeOutcome) {
        self.total_sent += 1;
        self.last_ok = outcome.ok;
        self.last_error = outcome.error.clone();

        if outcome.ok {
            self.total_ok += 1;
            self.consecutive_failures = 0;
            if let Some(ms) = outcome.latency_ms {
                self.last_ms = Some(ms);
                self.sum_ms += ms;
                self.min_ms = Some(self.min_ms.map_or(ms, |m| m.min(ms)));
                self.max_ms = Some(self.max_ms.map_or(ms, |m| m.max(ms)));
                if let Some(prev) = self.prev_ok_ms {
                    self.jitter_sum += (ms - prev).abs();
                    self.jitter_count += 1;
                }
                self.prev_ok_ms = Some(ms);
                self.push_history(Some(ms));
            } else {
                self.push_history(None);
            }
        } else {
            self.consecutive_failures += 1;
            self.last_ms = None;
            self.push_history(None);
        }
    }

    fn push_history(&mut self, value: Option<f64>) {
        if self.history.len() >= HISTORY_CAPACITY {
            self.history.pop_front();
        }
        self.history.push_back(value);
    }

    pub fn avg_ms(&self) -> Option<f64> {
        if self.total_ok == 0 {
            None
        } else {
            Some(self.sum_ms / self.total_ok as f64)
        }
    }

    pub fn jitter_ms(&self) -> Option<f64> {
        if self.jitter_count == 0 {
            None
        } else {
            Some(self.jitter_sum / self.jitter_count as f64)
        }
    }

    pub fn loss_percent(&self) -> f64 {
        if self.total_sent == 0 {
            0.0
        } else {
            ((self.total_sent - self.total_ok) as f64 / self.total_sent as f64) * 100.0
        }
    }
}

#[derive(Debug, Serialize)]
struct PersistentLogRecord<'a> {
    timestamp: DateTime<Local>,
    event: &'a str,
    kind: Option<&'a str>,
    cause: Option<OutageCause>,
    cause_label: Option<&'a str>,
    duration_secs: Option<f64>,
    peak_ms: Option<f64>,
    interface: &'a str,
    details: &'a str,
}

pub struct MonitorState {
    pub config: Config,
    pub lang: Lang,
    pub started_at: DateTime<Local>,
    pub started_instant: Instant,
    pub state: ConnectionState,
    pub paused: bool,
    pub notify_enabled: bool,
    pub log_path: PathBuf,

    pub iface: InterfaceSnapshot,
    pub resolved_ip: Option<String>,
    pub rx_bytes_per_sec: f64,
    pub tx_bytes_per_sec: f64,
    prev_rx_bytes: Option<u64>,
    prev_tx_bytes: Option<u64>,
    prev_tick_instant: Option<Instant>,
    initial_carrier_changes: Option<u64>,
    prev_carrier_changes: Option<u64>,
    pub session_carrier_flaps: u64,

    pub gateway_stats: ProbeStats,
    pub primary_wan_stats: ProbeStats,
    pub secondary_wan_stats: ProbeStats,
    pub dns_stats: ProbeStats,
    pub target_stats: ProbeStats,

    pub total_ticks: u64,
    pub online_ticks: u64,
    pub degraded_ticks: u64,
    pub offline_ticks: u64,

    pub timeline: VecDeque<ConnectionState>,
    pub outages: Vec<OutageEvent>,
    pub active_outage: Option<OutageEvent>,
    active_outage_start_instant: Option<Instant>,
    next_outage_id: usize,

    pub logs: VecDeque<ActivityLogEntry>,
    pub toast: Option<(String, Instant)>,
}

impl MonitorState {
    pub fn new(config: Config) -> Self {
        let log_path = config.resolved_log_path();
        let notify_enabled = config.notify;
        let lang = config.lang;
        let primary_wan = config.primary_ping.clone();
        let secondary_wan = config.secondary_ping.clone();
        let target_label = format!("{}:{}", config.target, config.port);
        let dns_target = config.target.clone();

        let mut state = Self {
            config,
            lang,
            started_at: Local::now(),
            started_instant: Instant::now(),
            state: ConnectionState::Initializing,
            paused: false,
            notify_enabled,
            log_path,
            iface: InterfaceSnapshot::default(),
            resolved_ip: None,
            rx_bytes_per_sec: 0.0,
            tx_bytes_per_sec: 0.0,
            prev_rx_bytes: None,
            prev_tx_bytes: None,
            prev_tick_instant: None,
            initial_carrier_changes: None,
            prev_carrier_changes: None,
            session_carrier_flaps: 0,
            gateway_stats: ProbeStats::new("-"),
            primary_wan_stats: ProbeStats::new(primary_wan),
            secondary_wan_stats: ProbeStats::new(secondary_wan),
            dns_stats: ProbeStats::new(dns_target),
            target_stats: ProbeStats::new(target_label),
            total_ticks: 0,
            online_ticks: 0,
            degraded_ticks: 0,
            offline_ticks: 0,
            timeline: VecDeque::with_capacity(HISTORY_CAPACITY),
            outages: Vec::new(),
            active_outage: None,
            active_outage_start_instant: None,
            next_outage_id: 1,
            logs: VecDeque::with_capacity(MAX_ACTIVITY_LOGS),
            toast: None,
        };

        let start_msg = match lang {
            Lang::En => format!(
                "Monitoring started (web check: {}:{}, interval: {}ms, stall threshold: {:.0}ms)",
                state.config.target,
                state.config.port,
                state.config.interval_ms,
                state.config.stall_ms
            ),
            Lang::Tr => format!(
                "İzleme başlatıldı (web testi: {}:{}, aralık: {}ms, takılma eşiği: {:.0}ms)",
                state.config.target,
                state.config.port,
                state.config.interval_ms,
                state.config.stall_ms
            ),
        };
        state.push_log(LogSeverity::Info, start_msg);
        state
    }

    pub fn strings(&self) -> Strings {
        Strings::new(self.lang)
    }

    pub fn toggle_lang(&mut self) {
        self.lang = self.lang.toggle();
        let msg = self.strings().toast_lang_switched().to_string();
        self.set_toast(msg);
    }

    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    pub fn current_toast(&self) -> Option<&str> {
        self.toast.as_ref().and_then(|(msg, at)| {
            if at.elapsed().as_secs() < 5 {
                Some(msg.as_str())
            } else {
                None
            }
        })
    }

    pub fn reset_session(&mut self) {
        self.started_at = Local::now();
        self.started_instant = Instant::now();
        self.state = ConnectionState::Initializing;
        self.resolved_ip = None;
        self.rx_bytes_per_sec = 0.0;
        self.tx_bytes_per_sec = 0.0;
        self.prev_rx_bytes = None;
        self.prev_tx_bytes = None;
        self.prev_tick_instant = None;
        self.total_ticks = 0;
        self.online_ticks = 0;
        self.degraded_ticks = 0;
        self.offline_ticks = 0;
        self.timeline.clear();
        self.outages.clear();
        self.active_outage = None;
        self.active_outage_start_instant = None;
        self.next_outage_id = 1;
        self.session_carrier_flaps = 0;
        self.initial_carrier_changes = Some(self.iface.carrier_changes);
        self.prev_carrier_changes = Some(self.iface.carrier_changes);

        let gw_target = self.gateway_stats.target.clone();
        self.gateway_stats = ProbeStats::new(gw_target);
        self.primary_wan_stats = ProbeStats::new(self.config.primary_ping.clone());
        self.secondary_wan_stats = ProbeStats::new(self.config.secondary_ping.clone());
        self.dns_stats = ProbeStats::new(self.config.target.clone());
        self.target_stats = ProbeStats::new(format!("{}:{}", self.config.target, self.config.port));
        self.logs.clear();
        let msg = self.strings().toast_reset().to_string();
        self.push_log(LogSeverity::Info, msg.clone());
        self.set_toast(msg);
    }

    pub fn uptime_percent(&self) -> f64 {
        if self.total_ticks == 0 {
            100.0
        } else {
            ((self.online_ticks + self.degraded_ticks) as f64 / self.total_ticks as f64) * 100.0
        }
    }

    pub fn hard_outage_count(&self) -> usize {
        self.outages.iter().filter(|o| !o.cause.is_stall()).count()
            + usize::from(
                self.active_outage
                    .as_ref()
                    .is_some_and(|o| !o.cause.is_stall()),
            )
    }

    pub fn stall_count(&self) -> usize {
        self.outages.iter().filter(|o| o.cause.is_stall()).count()
            + usize::from(
                self.active_outage
                    .as_ref()
                    .is_some_and(|o| o.cause.is_stall()),
            )
    }

    pub fn total_incident_count(&self) -> usize {
        self.outages.len() + usize::from(self.active_outage.is_some())
    }

    pub fn total_downtime_secs(&self) -> f64 {
        let past: f64 = self.outages.iter().map(|o| o.duration_secs).sum();
        let active = self
            .active_outage_start_instant
            .map(|inst| inst.elapsed().as_secs_f64())
            .unwrap_or(0.0);
        past + active
    }

    pub fn all_outages_newest_first(&self) -> Vec<OutageEvent> {
        let mut items: Vec<OutageEvent> = Vec::with_capacity(self.total_incident_count());
        if let Some(mut active) = self.active_outage.clone() {
            if let Some(inst) = self.active_outage_start_instant {
                let elapsed = inst.elapsed().as_secs_f64();
                let peak_s = active.peak_ms.unwrap_or(0.0) / 1000.0;
                active.duration_secs = elapsed.max(peak_s);
            }
            items.push(active);
        }
        items.extend(self.outages.iter().rev().cloned());
        items
    }

    pub fn cause_breakdown(&self) -> Vec<(OutageCause, usize, f64)> {
        let mut map: HashMap<OutageCause, (usize, f64)> = HashMap::new();
        for o in self.all_outages_newest_first() {
            let entry = map.entry(o.cause).or_insert((0, 0.0));
            entry.0 += 1;
            entry.1 += o.duration_secs;
        }
        let mut vec: Vec<(OutageCause, usize, f64)> = map
            .into_iter()
            .map(|(cause, (count, dur))| (cause, count, dur))
            .collect();
        vec.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.total_cmp(&a.2)));
        vec
    }

    /// Plain-language health summary so even a non-technical user immediately understands
    /// whether the network is healthy, where the problem is, and what to check.
    pub fn health_summary(&self) -> HealthSummary {
        let s = self.strings();
        let lang = self.lang;

        if self.total_ticks == 0 {
            return HealthSummary {
                grade: HealthGrade::Starting,
                score: 100,
                badge: match lang {
                    Lang::En => "CHECKING".into(),
                    Lang::Tr => "KONTROL EDİLİYOR".into(),
                },
                headline: match lang {
                    Lang::En => "Checking your network connection...".into(),
                    Lang::Tr => "Ağ bağlantınız kontrol ediliyor...".into(),
                },
                advice: match lang {
                    Lang::En => "Testing router, internet, DNS, and web connectivity.".into(),
                    Lang::Tr => "Router, internet, DNS ve web erişimi test ediliyor.".into(),
                },
            };
        }

        let hard = self.hard_outage_count();
        let stalls = self.stall_count();
        let loss = self
            .primary_wan_stats
            .loss_percent()
            .max(self.target_stats.loss_percent());
        let wifi_ps_on = self
            .iface
            .wifi
            .as_ref()
            .and_then(|w| w.power_save)
            .unwrap_or(false);
        let weak_wifi = self
            .iface
            .wifi
            .as_ref()
            .and_then(|w| w.signal_dbm)
            .is_some_and(|dbm| dbm < -75);

        let mut score: i32 = 100;
        if self.state == ConnectionState::Offline {
            score = 15;
        } else {
            if self.state == ConnectionState::Degraded {
                score -= 20;
            }
            score -= ((hard * 15).min(60)) as i32;
            score -= ((stalls * 7).min(35)) as i32;
            score -= (loss.round() as i32).min(25);
            if weak_wifi {
                score -= 8;
            }
            if self.session_carrier_flaps > 0 {
                score -= 10;
            }
        }
        let score = score.clamp(0, 100) as u8;

        // 1. Currently Offline (hard drop right now)
        if self.state == ConnectionState::Offline {
            let cause = self
                .active_outage
                .as_ref()
                .map(|o| o.cause)
                .unwrap_or(OutageCause::WanOutage);
            let headline = match (lang, cause) {
                (Lang::En, OutageCause::LinkDown) => {
                    "NO CONNECTION — Your Wi-Fi or Ethernet cable disconnected from this computer."
                }
                (Lang::En, OutageCause::GatewayUnreachable) => {
                    "NO CONNECTION — Cannot reach your router or modem."
                }
                (Lang::En, OutageCause::WanOutage) => {
                    "NO INTERNET — Your router works, but your internet provider/modem is offline."
                }
                (Lang::En, OutageCause::DnsFailure) => {
                    "WEBSITES UNREACHABLE — Internet is connected, but domain names (DNS) are failing."
                }
                (Lang::En, _) => {
                    "CONNECTION ISSUE — General internet responds, but web access is failing."
                }
                (Lang::Tr, OutageCause::LinkDown) => {
                    "BAĞLANTI YOK — Wi-Fi veya Ethernet kablosu bu bilgisayardan koptu."
                }
                (Lang::Tr, OutageCause::GatewayUnreachable) => {
                    "BAĞLANTI YOK — Evdeki modem/router'a ulaşılamıyor."
                }
                (Lang::Tr, OutageCause::WanOutage) => {
                    "İNTERNET YOK — Router çalışıyor ama ISS / modemden internet gelmiyor."
                }
                (Lang::Tr, OutageCause::DnsFailure) => {
                    "SİTELERE ERİŞİLEMİYOR — İnternet var ama site isimleri (DNS) çözümlenemiyor."
                }
                (Lang::Tr, _) => {
                    "BAĞLANTI SORUNU — Genel internet var ama web bağlantıları başarısız."
                }
            };
            return HealthSummary {
                grade: HealthGrade::Poor,
                score,
                badge: match lang {
                    Lang::En => "PROBLEM NOW".into(),
                    Lang::Tr => "KOPMA VAR".into(),
                },
                headline: headline.into(),
                advice: s.cause_hint(cause).into(),
            };
        }

        // 2. Currently experiencing a stall or slowdown
        if self.state == ConnectionState::Degraded {
            let active_cause = self.active_outage.as_ref().map(|o| o.cause);
            let headline = match lang {
                Lang::En => "CONNECTION STUTTERING — Your network just paused or slowed down.",
                Lang::Tr => "BAĞLANTI TAKILIYOR — Ağınızda anlık yavaşlama veya paket kaybı var.",
            };
            let mut advice = active_cause
                .map(|c| s.cause_hint(c).to_string())
                .unwrap_or_else(|| match lang {
                    Lang::En => "Latency spiked above normal; audio/video streams may buffer.".into(),
                    Lang::Tr => "Gecikme normalin üstüne çıktı; yayın veya aramalarda takılma olabilir.".into(),
                });
            if wifi_ps_on {
                advice.push_str(match lang {
                    Lang::En => " (Wi-Fi Power Save is ON — turning it off often fixes this.)",
                    Lang::Tr => " (Wi-Fi Güç Tasarrufu AÇIK — kapatmak genelde bunu çözer.)",
                });
            }
            return HealthSummary {
                grade: HealthGrade::Fair,
                score,
                badge: match lang {
                    Lang::En => "UNSTABLE".into(),
                    Lang::Tr => "TAKILMA VAR".into(),
                },
                headline: headline.into(),
                advice,
            };
        }

        // 3. Currently Online, but drops or stalls happened earlier in this session
        if hard > 0 || stalls > 0 {
            let grade = if hard >= 2 || score < 65 {
                HealthGrade::Poor
            } else {
                HealthGrade::Fair
            };
            let badge = match (lang, grade) {
                (Lang::En, HealthGrade::Poor) => "UNRELIABLE".into(),
                (Lang::En, _) => "MINOR ISSUES".into(),
                (Lang::Tr, HealthGrade::Poor) => "SORUNLU AĞ".into(),
                (Lang::Tr, _) => "KISA TAKILMALAR".into(),
            };
            let headline = match lang {
                Lang::En => format!(
                    "Online now, but {} full drop(s) and {} brief stutter(s) detected in this session.",
                    hard, stalls
                ),
                Lang::Tr => format!(
                    "Şu an bağlısınız, ancak bu oturumda {} kopma ve {} kısa takılma tespit edildi.",
                    hard, stalls
                ),
            };
            let top_cause = self.cause_breakdown().into_iter().next().map(|(c, _, _)| c);
            let mut advice = match top_cause {
                Some(c) => match lang {
                    Lang::En => format!("Main suspect: {} — {}", s.cause_label(c), s.cause_hint(c)),
                    Lang::Tr => format!("Ana şüpheli: {} — {}", s.cause_label(c), s.cause_hint(c)),
                },
                None => String::new(),
            };
            if wifi_ps_on {
                advice.push_str(match lang {
                    Lang::En => " Tip: Wi-Fi Power Save is ON (can cause brief drops).",
                    Lang::Tr => " İpucu: Wi-Fi Güç Tasarrufu AÇIK (anlık kopmalara yol açabilir).",
                });
            }
            return HealthSummary {
                grade,
                score,
                badge,
                headline,
                advice,
            };
        }

        // 4. Online with 0 incidents — check passive warnings (weak Wi-Fi or Wi-Fi power_save ON)
        if weak_wifi {
            return HealthSummary {
                grade: HealthGrade::Good,
                score,
                badge: match lang {
                    Lang::En => "WEAK WI-FI".into(),
                    Lang::Tr => "ZAYIF WI-FI".into(),
                },
                headline: match lang {
                    Lang::En => "Online with no drops, but your Wi-Fi signal is weak.".into(),
                    Lang::Tr => "Bağlantı var ve kopma yok, ancak Wi-Fi sinyaliniz zayıf.".into(),
                },
                advice: match lang {
                    Lang::En => "Moving closer to the router or using Ethernet can prevent future stutters.".into(),
                    Lang::Tr => "Modeme yaklaşmak veya Ethernet kablosu kullanmak olası takılmaları önler.".into(),
                },
            };
        }

        if wifi_ps_on && (self.iface.tx_dropped > 50 || self.iface.rx_dropped > 500) {
            return HealthSummary {
                grade: HealthGrade::Good,
                score,
                badge: match lang {
                    Lang::En => "HEALTHY (TIP)".into(),
                    Lang::Tr => "İYİ (İPUCU)".into(),
                },
                headline: match lang {
                    Lang::En => "Connection is stable right now (no drops detected yet).".into(),
                    Lang::Tr => "Bağlantı şu an stabil (henüz kopma tespit edilmedi).".into(),
                },
                advice: match lang {
                    Lang::En => "Heads up: Wi-Fi Power Save is ON and your adapter shows past packet drops. Disabling Power Save is recommended.".into(),
                    Lang::Tr => "Bilgi: Wi-Fi Güç Tasarrufu AÇIK ve ağ kartınızda geçmiş paket kayıpları görünüyor. Güç tasarrufunu kapatmanız önerilir.".into(),
                },
            };
        }

        HealthSummary {
            grade: HealthGrade::Excellent,
            score,
            badge: match lang {
                Lang::En => "HEALTHY".into(),
                Lang::Tr => "SORUNSUZ".into(),
            },
            headline: match lang {
                Lang::En => "Your internet connection looks healthy and stable.".into(),
                Lang::Tr => "İnternet bağlantınız sağlıklı ve stabil görünüyor.".into(),
            },
            advice: match lang {
                Lang::En => "No drops or stutters detected. Browsing, calls, and streaming should work smoothly.".into(),
                Lang::Tr => "Kopma veya takılma tespit edilmedi. Gezinme, aramalar ve yayınlar sorunsuz çalışmalı.".into(),
            },
        }
    }

    pub fn push_log(&mut self, severity: LogSeverity, message: impl Into<String>) {
        if self.logs.len() >= MAX_ACTIVITY_LOGS {
            self.logs.pop_front();
        }
        self.logs.push_back(ActivityLogEntry {
            timestamp: Local::now(),
            severity,
            message: message.into(),
        });
    }

    pub fn ingest(&mut self, sample: TickSample) {
        let now_inst = Instant::now();
        let now_local = Local::now();
        let s = self.strings();

        // Interface RX/TX speed and carrier_changes tracking
        if let (Some(prev_rx), Some(prev_tx), Some(prev_t)) = (
            self.prev_rx_bytes,
            self.prev_tx_bytes,
            self.prev_tick_instant,
        ) {
            let dt = now_inst.duration_since(prev_t).as_secs_f64().max(0.1);
            if self.iface.name == sample.iface.name {
                self.rx_bytes_per_sec = sample.iface.rx_bytes.saturating_sub(prev_rx) as f64 / dt;
                self.tx_bytes_per_sec = sample.iface.tx_bytes.saturating_sub(prev_tx) as f64 / dt;
            } else {
                self.rx_bytes_per_sec = 0.0;
                self.tx_bytes_per_sec = 0.0;
                let msg = match self.lang {
                    Lang::En => format!(
                        "Active network interface changed: {} -> {}",
                        self.iface.name, sample.iface.name
                    ),
                    Lang::Tr => format!(
                        "Aktif ağ arayüzü değişti: {} -> {}",
                        self.iface.name, sample.iface.name
                    ),
                };
                self.push_log(LogSeverity::Warn, msg);
                self.initial_carrier_changes = Some(sample.iface.carrier_changes);
                self.prev_carrier_changes = Some(sample.iface.carrier_changes);
            }
        }

        if let Some(prev_cc) = self.prev_carrier_changes {
            if self.iface.name == sample.iface.name && sample.iface.carrier_changes > prev_cc {
                let delta = sample.iface.carrier_changes - prev_cc;
                self.session_carrier_flaps += delta;
                let msg = match self.lang {
                    Lang::En => format!(
                        "Physical link flap detected ({} carrier_changes +{})",
                        sample.iface.name, delta
                    ),
                    Lang::Tr => format!(
                        "Fiziksel link dalgalanması tespit edildi ({} carrier_changes +{})",
                        sample.iface.name, delta
                    ),
                };
                self.push_log(LogSeverity::Warn, msg);
            }
        } else {
            self.initial_carrier_changes = Some(sample.iface.carrier_changes);
        }

        self.prev_carrier_changes = Some(sample.iface.carrier_changes);
        self.prev_rx_bytes = Some(sample.iface.rx_bytes);
        self.prev_tx_bytes = Some(sample.iface.tx_bytes);
        self.prev_tick_instant = Some(now_inst);

        self.iface = sample.iface.clone();
        self.resolved_ip = sample.resolved_ip.clone();
        self.gateway_stats.target = self
            .iface
            .gateway
            .clone()
            .unwrap_or_else(|| "none".to_string());

        self.gateway_stats.record(&sample.gateway);
        self.primary_wan_stats.record(&sample.primary_wan);
        self.secondary_wan_stats.record(&sample.secondary_wan);
        self.dns_stats.record(&sample.dns);
        self.target_stats.record(&sample.target_tcp);

        let classification = classify_sample(
            &sample,
            self.config.high_latency_ms,
            self.config.stall_ms,
        );
        let new_state = classification.state;

        self.total_ticks += 1;
        match new_state {
            ConnectionState::Online => self.online_ticks += 1,
            ConnectionState::Degraded => self.degraded_ticks += 1,
            ConnectionState::Offline => self.offline_ticks += 1,
            ConnectionState::Initializing => {}
        }

        if self.timeline.len() >= HISTORY_CAPACITY {
            self.timeline.pop_front();
        }
        self.timeline.push_back(new_state);

        // Outage + Micro-outage (Stall) state machine
        if let Some(cause) = classification.incident_cause {
            let detail_str = classification.details;
            let peak_ms = classification.peak_ms;

            if let Some(ref mut active) = self.active_outage {
                active.failed_ticks += 1;
                if let Some(p) = peak_ms {
                    active.peak_ms = Some(active.peak_ms.map_or(p, |cur| cur.max(p)));
                }
                if let Some(start_inst) = self.active_outage_start_instant {
                    let elapsed = start_inst.elapsed().as_secs_f64();
                    let peak_s = active.peak_ms.unwrap_or(0.0) / 1000.0;
                    active.duration_secs = elapsed.max(peak_s);
                }
                if cause_priority(cause) < cause_priority(active.cause) {
                    active.cause = cause;
                    active.details = detail_str;
                }
            } else {
                let id = self.next_outage_id;
                self.next_outage_id += 1;
                let init_dur = peak_ms.map(|p| p / 1000.0).unwrap_or(0.0);
                let ev = OutageEvent {
                    id,
                    start_time: now_local,
                    end_time: None,
                    duration_secs: init_dur,
                    cause,
                    peak_ms,
                    details: detail_str.clone(),
                    interface: self.iface.name.clone(),
                    failed_ticks: 1,
                };
                self.active_outage = Some(ev);
                self.active_outage_start_instant = Some(now_inst);

                let sev = if cause.is_stall() {
                    LogSeverity::Warn
                } else {
                    LogSeverity::Error
                };
                let msg = format!(
                    "{} #{} [{}] - {}",
                    s.cause_kind_tag(cause),
                    id,
                    s.cause_label(cause),
                    detail_str
                );
                self.push_log(sev, msg);

                let log_event = if cause.is_stall() {
                    "stall_start"
                } else {
                    "outage_start"
                };
                self.append_persistent_log(
                    log_event,
                    Some(cause),
                    None,
                    peak_ms,
                    &self.iface.name,
                    &detail_str,
                );
                if self.notify_enabled {
                    let (title, urgency) = match (self.lang, cause.is_stall()) {
                        (Lang::En, true) => ("NetWatch: Network Stall", "normal"),
                        (Lang::En, false) => ("NetWatch: Connection Dropped", "critical"),
                        (Lang::Tr, true) => ("NetWatch: Ağ Takılması", "normal"),
                        (Lang::Tr, false) => ("NetWatch: Ağ Kopması", "critical"),
                    };
                    send_desktop_notification(
                        title,
                        &format!("{} ({})", s.cause_label(cause), detail_str),
                        urgency,
                    );
                }
            }
        } else {
            if let Some(mut active) = self.active_outage.take() {
                let elapsed = self
                    .active_outage_start_instant
                    .take()
                    .map(|inst| inst.elapsed().as_secs_f64())
                    .unwrap_or(0.0);
                let peak_s = active.peak_ms.unwrap_or(0.0) / 1000.0;
                let dur = elapsed.max(peak_s);
                active.end_time = Some(now_local);
                active.duration_secs = dur;

                let msg = match self.lang {
                    Lang::En => format!(
                        "RECOVERED ({} #{}: {} - {})",
                        s.cause_kind_tag(active.cause),
                        active.id,
                        s.format_duration(dur),
                        s.cause_label(active.cause)
                    ),
                    Lang::Tr => format!(
                        "NORMALE DÖNDÜ ({} #{}: {} - {})",
                        s.cause_kind_tag(active.cause),
                        active.id,
                        s.format_duration(dur),
                        s.cause_label(active.cause)
                    ),
                };
                self.push_log(LogSeverity::Recovery, msg);

                let log_event = if active.cause.is_stall() {
                    "stall_end"
                } else {
                    "outage_end"
                };
                self.append_persistent_log(
                    log_event,
                    Some(active.cause),
                    Some(dur),
                    active.peak_ms,
                    &active.interface,
                    &active.details,
                );
                if self.notify_enabled && !active.cause.is_stall() {
                    let title = match self.lang {
                        Lang::En => "NetWatch: Connection Restored",
                        Lang::Tr => "NetWatch: Bağlantı Geri Geldi",
                    };
                    let body = format!(
                        "#{} ({}) - {}",
                        active.id,
                        s.format_duration(dur),
                        s.cause_label(active.cause)
                    );
                    send_desktop_notification(title, &body, "normal");
                }
                self.outages.push(active);
            }

            if new_state == ConnectionState::Degraded && self.state != ConnectionState::Degraded {
                let msg = match self.lang {
                    Lang::En => format!("High latency / jitter: {}", classification.details),
                    Lang::Tr => format!("Yüksek gecikme / dalgalanma: {}", classification.details),
                };
                self.push_log(LogSeverity::Warn, msg);
            }
        }

        self.state = new_state;
    }

    fn append_persistent_log(
        &self,
        event: &str,
        cause: Option<OutageCause>,
        duration_secs: Option<f64>,
        peak_ms: Option<f64>,
        interface: &str,
        details: &str,
    ) {
        if let Some(parent) = self.log_path.parent() {
            let _ = create_dir_all(parent);
        }
        let en = Strings::new(Lang::En);
        let rec = PersistentLogRecord {
            timestamp: Local::now(),
            event,
            kind: cause.map(|c| en.cause_kind_tag(c)),
            cause,
            cause_label: cause.map(|c| en.cause_label(c)),
            duration_secs,
            peak_ms,
            interface,
            details,
        };
        if let Ok(line) = serde_json::to_string(&rec) {
            if let Ok(mut f) = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.log_path)
            {
                let _ = writeln!(f, "{line}");
            }
        }
    }

    /// Exports a readable Markdown report in the currently active language.
    pub fn export_markdown_report(&self, dir: &Path) -> anyhow::Result<PathBuf> {
        let s = self.strings();
        let health = self.health_summary();
        let filename = format!(
            "netwatch-report-{}.md",
            Local::now().format("%Y%m%d-%H%M%S")
        );
        let path = dir.join(filename);
        let elapsed = self.started_instant.elapsed().as_secs() as f64;

        let mut md = String::new();
        match self.lang {
            Lang::En => {
                md.push_str("# NetWatch Network Health & Outage Report\n\n");
                md.push_str(&format!(
                    "- **Overall Health:** `{}/100 ({})` — {}\n",
                    health.score, health.badge, health.headline
                ));
                md.push_str(&format!("- **Recommendation:** {}\n", health.advice));
                md.push_str(&format!(
                    "- **Started:** {}\n",
                    self.started_at.format("%Y-%m-%d %H:%M:%S")
                ));
                md.push_str(&format!(
                    "- **Generated:** {}\n",
                    Local::now().format("%Y-%m-%d %H:%M:%S")
                ));
                md.push_str(&format!("- **Duration:** {}\n", s.format_duration(elapsed)));
                md.push_str(&format!(
                    "- **Web Test Endpoint:** `{}:{}`{}\n",
                    self.config.target,
                    self.config.port,
                    self.resolved_ip
                        .as_deref()
                        .map(|ip| format!(" (IP: `{ip}`)"))
                        .unwrap_or_default()
                ));
                md.push_str(&format!(
                    "- **Interface:** `{}` (Driver: `{}`, State: `{}`, Carrier: `{}`, Session Link Flaps: `{}`)\n",
                    self.iface.name,
                    self.iface.driver.as_deref().unwrap_or("-"),
                    self.iface.operstate,
                    if self.iface.carrier { "UP" } else { "DOWN" },
                    self.session_carrier_flaps
                ));
                if let Some(ref wifi) = self.iface.wifi {
                    md.push_str(&format!(
                        "- **Wi-Fi:** SSID=`{}` | Signal=`{}` dBm | Freq=`{}` MHz | Bitrate=`{}` | Power Save=`{}`\n",
                        wifi.ssid.as_deref().unwrap_or("-"),
                        wifi.signal_dbm.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
                        wifi.freq_mhz.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
                        wifi.tx_bitrate.as_deref().unwrap_or("-"),
                        wifi.power_save.map(|on| if on { "ON" } else { "OFF" }).unwrap_or("-")
                    ));
                }
                md.push_str(&format!("- **Uptime:** `{:.2}%`\n", self.uptime_percent()));
                md.push_str(&format!(
                    "- **Full Drops:** `{}` | **Brief Stalls:** `{}` (Total Impact: `{}`)\n\n",
                    self.hard_outage_count(),
                    self.stall_count(),
                    s.format_duration(self.total_downtime_secs())
                ));

                md.push_str("## Probe Summary\n\n");
                md.push_str("| Layer | Target | Avg (ms) | Min (ms) | Max (ms) | Jitter (ms) | Packet Loss |\n");
                md.push_str("|---|---|---:|---:|---:|---:|---:|\n");
            }
            Lang::Tr => {
                md.push_str("# NetWatch Ağ Sağlığı ve Kopma Raporu\n\n");
                md.push_str(&format!(
                    "- **Genel Sağlık:** `{}/100 ({})` — {}\n",
                    health.score, health.badge, health.headline
                ));
                md.push_str(&format!("- **Öneri:** {}\n", health.advice));
                md.push_str(&format!(
                    "- **Başlangıç:** {}\n",
                    self.started_at.format("%Y-%m-%d %H:%M:%S")
                ));
                md.push_str(&format!(
                    "- **Rapor Zamanı:** {}\n",
                    Local::now().format("%Y-%m-%d %H:%M:%S")
                ));
                md.push_str(&format!("- **İzleme Süresi:** {}\n", s.format_duration(elapsed)));
                md.push_str(&format!(
                    "- **Web Test Adresi:** `{}:{}`{}\n",
                    self.config.target,
                    self.config.port,
                    self.resolved_ip
                        .as_deref()
                        .map(|ip| format!(" (IP: `{ip}`)"))
                        .unwrap_or_default()
                ));
                md.push_str(&format!(
                    "- **Arayüz:** `{}` (Sürücü: `{}`, Durum: `{}`, Carrier: `{}`, Link Dalgalanması: `{}`)\n",
                    self.iface.name,
                    self.iface.driver.as_deref().unwrap_or("-"),
                    self.iface.operstate,
                    if self.iface.carrier { "VAR" } else { "YOK" },
                    self.session_carrier_flaps
                ));
                if let Some(ref wifi) = self.iface.wifi {
                    md.push_str(&format!(
                        "- **Wi-Fi:** SSID=`{}` | Sinyal=`{}` dBm | Frekans=`{}` MHz | Hız=`{}` | Güç Tasarrufu=`{}`\n",
                        wifi.ssid.as_deref().unwrap_or("-"),
                        wifi.signal_dbm.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
                        wifi.freq_mhz.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
                        wifi.tx_bitrate.as_deref().unwrap_or("-"),
                        wifi.power_save.map(|on| if on { "AÇIK" } else { "KAPALI" }).unwrap_or("-")
                    ));
                }
                md.push_str(&format!("- **Erişilebilirlik (Uptime):** `{:.2}%`\n", self.uptime_percent()));
                md.push_str(&format!(
                    "- **Tam Kopma:** `{}` | **Kısa Takılma:** `{}` (Toplam Etki: `{}`)\n\n",
                    self.hard_outage_count(),
                    self.stall_count(),
                    s.format_duration(self.total_downtime_secs())
                ));

                md.push_str("## Katman Bazlı Ölçüm Özeti\n\n");
                md.push_str("| Katman | Hedef | Ort (ms) | Min (ms) | Maks (ms) | Jitter (ms) | Paket Kaybı |\n");
                md.push_str("|---|---|---:|---:|---:|---:|---:|\n");
            }
        }

        let probe_rows = [
            (s.probe_gateway(), &self.gateway_stats),
            (s.probe_primary_wan(), &self.primary_wan_stats),
            (s.probe_secondary_wan(), &self.secondary_wan_stats),
            (s.probe_dns(), &self.dns_stats),
            (s.probe_web(), &self.target_stats),
        ];
        for (label, p) in probe_rows {
            md.push_str(&format!(
                "| {} | `{}` | {} | {} | {} | {} | {:.1}% |\n",
                label,
                p.target,
                fmt_opt_ms(p.avg_ms()),
                fmt_opt_ms(p.min_ms),
                fmt_opt_ms(p.max_ms),
                fmt_opt_ms(p.jitter_ms()),
                p.loss_percent()
            ));
        }
        md.push('\n');

        let breakdown = self.cause_breakdown();
        if !breakdown.is_empty() {
            match self.lang {
                Lang::En => {
                    md.push_str("## Root Cause Breakdown\n\n");
                    md.push_str("| Type | Cause | Count | Total Duration | Explanation |\n");
                }
                Lang::Tr => {
                    md.push_str("## Kopma & Takılma Nedenleri Dağılımı\n\n");
                    md.push_str("| Tür | Neden | Adet | Toplam Süre | Açıklama |\n");
                }
            }
            md.push_str("|---|---|---:|---:|---|\n");
            for (cause, count, dur) in breakdown {
                md.push_str(&format!(
                    "| {} | {} | {} | {} | {} |\n",
                    s.cause_kind_tag(cause),
                    s.cause_label(cause),
                    count,
                    s.format_duration(dur),
                    s.cause_hint(cause)
                ));
            }
            md.push('\n');
        }

        match self.lang {
            Lang::En => md.push_str("## Recorded Drops & Stalls\n\n"),
            Lang::Tr => md.push_str("## Kaydedilen Kopma ve Takılmalar\n\n"),
        }
        let outages = self.all_outages_newest_first();
        if outages.is_empty() {
            md.push_str(&format!("_{}_\n", s.report_no_incidents()));
        } else {
            match self.lang {
                Lang::En => {
                    md.push_str("| # | Type | Start | End | Duration | Cause | Interface | Layer Snapshot & Details |\n");
                }
                Lang::Tr => {
                    md.push_str("| # | Tür | Başlangıç | Bitiş | Süre | Neden | Arayüz | Anlık Katman Ölçümü & Detay |\n");
                }
            }
            md.push_str("|---:|---|---|---|---:|---|---|---|\n");
            for o in outages.iter().rev() {
                let end_str = o
                    .end_time
                    .map(|t| t.format("%H:%M:%S").to_string())
                    .unwrap_or_else(|| s.ongoing_label().into());
                md.push_str(&format!(
                    "| {} | {} | {} | {} | {} | {} | `{}` | {} |\n",
                    o.id,
                    s.cause_kind_tag(o.cause),
                    o.start_time.format("%H:%M:%S"),
                    end_str,
                    s.format_duration(o.duration_secs),
                    s.cause_label(o.cause),
                    o.interface,
                    o.details
                ));
            }
        }

        match self.lang {
            Lang::En => md.push_str("\n## NIC Error Counters\n\n"),
            Lang::Tr => md.push_str("\n## Ağ Kartı Hata Sayaçları\n\n"),
        }
        md.push_str(&format!(
            "- RX Dropped: `{}` | TX Dropped: `{}` | RX Errors: `{}` | TX Errors: `{}` | Total `carrier_changes`: `{}`\n",
            self.iface.rx_dropped,
            self.iface.tx_dropped,
            self.iface.rx_errors,
            self.iface.tx_errors,
            self.iface.carrier_changes
        ));

        std::fs::write(&path, md)?;
        Ok(path)
    }
}

#[derive(Debug, Clone)]
pub struct SampleClassification {
    pub state: ConnectionState,
    pub incident_cause: Option<OutageCause>,
    pub peak_ms: Option<f64>,
    pub details: String,
}

fn cause_priority(cause: OutageCause) -> u8 {
    match cause {
        OutageCause::LinkDown => 0,
        OutageCause::GatewayUnreachable => 1,
        OutageCause::WanOutage => 2,
        OutageCause::DnsFailure => 3,
        OutageCause::TargetUnreachable => 4,
        OutageCause::LocalStall => 5,
        OutageCause::WanStall => 6,
        OutageCause::DnsStall => 7,
        OutageCause::TargetStall => 8,
    }
}

fn layer_snapshot_summary(sample: &TickSample) -> String {
    let fmt_p = |p: &ProbeOutcome| -> String {
        if p.ok {
            p.latency_ms
                .map(|m| format!("{m:.0}ms"))
                .unwrap_or_else(|| "OK".into())
        } else {
            "X".into()
        }
    };
    format!(
        "GW:{} 1.1:{} 8.8:{} DNS:{} Web:{}",
        fmt_p(&sample.gateway),
        fmt_p(&sample.primary_wan),
        fmt_p(&sample.secondary_wan),
        fmt_p(&sample.dns),
        fmt_p(&sample.target_tcp)
    )
}

pub fn classify_sample(
    sample: &TickSample,
    high_latency_ms: f64,
    stall_ms: f64,
) -> SampleClassification {
    let snap = layer_snapshot_summary(sample);

    // 1. Physical adapter / link check
    if sample.iface.operstate == "down" || !sample.iface.carrier {
        return SampleClassification {
            state: ConnectionState::Offline,
            incident_cause: Some(OutageCause::LinkDown),
            peak_ms: None,
            details: format!(
                "iface={} operstate={} carrier={}",
                sample.iface.name, sample.iface.operstate, sample.iface.carrier
            ),
        };
    }

    let any_wan_ok = sample.primary_wan.ok || sample.secondary_wan.ok;

    // 2. Local router / gateway check (both gateway and external internet down)
    if !sample.gateway.ok && !any_wan_ok {
        return SampleClassification {
            state: ConnectionState::Offline,
            incident_cause: Some(OutageCause::GatewayUnreachable),
            peak_ms: None,
            details: format!(
                "gw={} | {}",
                sample.iface.gateway.as_deref().unwrap_or("none"),
                snap
            ),
        };
    }

    // 3. External internet (WAN) check
    if !any_wan_ok {
        return SampleClassification {
            state: ConnectionState::Offline,
            incident_cause: Some(OutageCause::WanOutage),
            peak_ms: None,
            details: format!("router OK, WAN down | {snap}"),
        };
    }

    // 4. DNS check
    if !sample.dns.ok {
        let tcp_note = if sample.target_tcp.ok {
            "pure DNS failure"
        } else {
            "DNS failure"
        };
        return SampleClassification {
            state: ConnectionState::Offline,
            incident_cause: Some(OutageCause::DnsFailure),
            peak_ms: None,
            details: format!("{tcp_note} | {snap}"),
        };
    }

    // 5. General HTTPS/TCP reachability check
    if !sample.target_tcp.ok {
        let err = sample.target_tcp.error.as_deref().unwrap_or("TCP error");
        return SampleClassification {
            state: ConnectionState::Offline,
            incident_cause: Some(OutageCause::TargetUnreachable),
            peak_ms: None,
            details: format!("{err} | {snap}"),
        };
    }

    // 6. Micro-outage / Stall detection
    let gw_ms = sample.gateway.latency_ms.unwrap_or(0.0);
    let p1_ms = sample.primary_wan.latency_ms.unwrap_or(0.0);
    let p2_ms = sample.secondary_wan.latency_ms.unwrap_or(0.0);
    let wan_max_ms = p1_ms.max(p2_ms);
    let dns_ms = sample.dns.latency_ms.unwrap_or(0.0);
    let target_ms = sample.target_tcp.latency_ms.unwrap_or(0.0);

    let peak_ms = [gw_ms, wan_max_ms, dns_ms, target_ms]
        .into_iter()
        .fold(0.0_f64, f64::max);

    if gw_ms >= stall_ms {
        return SampleClassification {
            state: ConnectionState::Degraded,
            incident_cause: Some(OutageCause::LocalStall),
            peak_ms: Some(peak_ms),
            details: format!("local network spike | {snap}"),
        };
    }

    if !sample.primary_wan.ok || !sample.secondary_wan.ok || wan_max_ms >= stall_ms {
        let note = if !sample.primary_wan.ok || !sample.secondary_wan.ok {
            "partial WAN loss"
        } else {
            "WAN latency spike"
        };
        return SampleClassification {
            state: ConnectionState::Degraded,
            incident_cause: Some(OutageCause::WanStall),
            peak_ms: Some(peak_ms.max(stall_ms)),
            details: format!("{note} | {snap}"),
        };
    }

    if dns_ms >= stall_ms {
        return SampleClassification {
            state: ConnectionState::Degraded,
            incident_cause: Some(OutageCause::DnsStall),
            peak_ms: Some(dns_ms),
            details: format!("DNS spike | {snap}"),
        };
    }

    if target_ms >= stall_ms {
        let syn_note = if target_ms >= 950.0 {
            "likely TCP SYN loss"
        } else {
            "web TCP spike"
        };
        return SampleClassification {
            state: ConnectionState::Degraded,
            incident_cause: Some(OutageCause::TargetStall),
            peak_ms: Some(target_ms),
            details: format!("{syn_note} | {snap}"),
        };
    }

    // 7. Moderate elevated latency (high_latency_ms <= ms < stall_ms)
    let mut warnings = Vec::new();
    if target_ms > high_latency_ms {
        warnings.push(format!("Web {target_ms:.0}ms"));
    }
    if dns_ms > high_latency_ms {
        warnings.push(format!("DNS {dns_ms:.0}ms"));
    }
    if wan_max_ms > high_latency_ms {
        warnings.push(format!("WAN {wan_max_ms:.0}ms"));
    }

    if !warnings.is_empty() {
        return SampleClassification {
            state: ConnectionState::Degraded,
            incident_cause: None,
            peak_ms: Some(peak_ms),
            details: format!("{} | {snap}", warnings.join(", ")),
        };
    }

    SampleClassification {
        state: ConnectionState::Online,
        incident_cause: None,
        peak_ms: None,
        details: String::new(),
    }
}

fn send_desktop_notification(title: &str, body: &str, urgency: &str) {
    let _ = std::process::Command::new("notify-send")
        .args(["-a", "NetWatch", "-u", urgency, title, body])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn format_rate(bytes_per_sec: f64) -> String {
    if bytes_per_sec < 1024.0 {
        format!("{bytes_per_sec:.0} B/s")
    } else if bytes_per_sec < 1024.0 * 1024.0 {
        format!("{:.1} KB/s", bytes_per_sec / 1024.0)
    } else {
        format!("{:.2} MB/s", bytes_per_sec / (1024.0 * 1024.0))
    }
}

fn fmt_opt_ms(v: Option<f64>) -> String {
    v.map(|ms| format!("{ms:.1}")).unwrap_or_else(|| "-".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn healthy_sample() -> TickSample {
        TickSample {
            iface: InterfaceSnapshot {
                name: "wlan0".into(),
                driver: Some("ath12k_wifi7_pci".into()),
                is_wireless: true,
                operstate: "up".into(),
                carrier: true,
                gateway: Some("192.168.1.1".into()),
                ..Default::default()
            },
            gateway: ProbeOutcome::success(2.1),
            primary_wan: ProbeOutcome::success(14.5),
            secondary_wan: ProbeOutcome::success(18.0),
            dns: ProbeOutcome::success(12.0),
            target_tcp: ProbeOutcome::success(25.0),
            resolved_ip: Some("104.16.132.229".into()),
        }
    }

    #[test]
    fn classifies_online_correctly() {
        let s = healthy_sample();
        let c = classify_sample(&s, 150.0, 400.0);
        assert_eq!(c.state, ConnectionState::Online);
        assert_eq!(c.incident_cause, None);
    }

    #[test]
    fn classifies_dns_failure_distinct_from_wan_outage() {
        let mut s = healthy_sample();
        s.dns = ProbeOutcome::failure("DNS timeout");
        let c = classify_sample(&s, 150.0, 400.0);
        assert_eq!(c.state, ConnectionState::Offline);
        assert_eq!(c.incident_cause, Some(OutageCause::DnsFailure));
        assert!(c.details.contains("pure DNS failure"));
    }

    #[test]
    fn classifies_wan_outage_when_gateway_is_up() {
        let mut s = healthy_sample();
        s.primary_wan = ProbeOutcome::failure("no reply");
        s.secondary_wan = ProbeOutcome::failure("no reply");
        s.dns = ProbeOutcome::failure("DNS timeout");
        s.target_tcp = ProbeOutcome::failure("TCP timeout");
        let c = classify_sample(&s, 150.0, 400.0);
        assert_eq!(c.state, ConnectionState::Offline);
        assert_eq!(c.incident_cause, Some(OutageCause::WanOutage));
    }

    #[test]
    fn classifies_gateway_unreachable() {
        let mut s = healthy_sample();
        s.gateway = ProbeOutcome::failure("no reply");
        s.primary_wan = ProbeOutcome::failure("no reply");
        s.secondary_wan = ProbeOutcome::failure("no reply");
        let c = classify_sample(&s, 150.0, 400.0);
        assert_eq!(c.state, ConnectionState::Offline);
        assert_eq!(c.incident_cause, Some(OutageCause::GatewayUnreachable));
    }

    #[test]
    fn router_dropping_icmp_does_not_cause_false_alarm() {
        let mut s = healthy_sample();
        s.gateway = ProbeOutcome::failure("no reply");
        let c = classify_sample(&s, 150.0, 400.0);
        assert_eq!(c.state, ConnectionState::Online);
        assert_eq!(c.incident_cause, None);
    }

    #[test]
    fn classifies_target_tcp_syn_retransmit_as_stall() {
        let mut s = healthy_sample();
        s.target_tcp = ProbeOutcome::success(1066.0);
        let c = classify_sample(&s, 150.0, 400.0);
        assert_eq!(c.state, ConnectionState::Degraded);
        assert_eq!(c.incident_cause, Some(OutageCause::TargetStall));
        assert!(c.details.contains("likely TCP SYN loss"));
        assert!(c.details.contains("Web:1066ms"));
    }

    #[test]
    fn classifies_local_wifi_stall_when_gateway_spikes() {
        let mut s = healthy_sample();
        s.gateway = ProbeOutcome::success(520.0);
        s.target_tcp = ProbeOutcome::success(610.0);
        let c = classify_sample(&s, 150.0, 400.0);
        assert_eq!(c.state, ConnectionState::Degraded);
        assert_eq!(c.incident_cause, Some(OutageCause::LocalStall));
    }

    #[test]
    fn health_summary_and_report_work_in_en_and_tr() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "netwatch_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let cfg = Config {
            lang: Lang::En,
            target: "cloudflare.com".into(),
            port: 443,
            interval_ms: 1000,
            timeout_ms: 1500,
            high_latency_ms: 150.0,
            stall_ms: 400.0,
            primary_ping: "1.1.1.1".into(),
            secondary_ping: "8.8.8.8".into(),
            interface: None,
            log: Some(tmp_dir.join("events.jsonl")),
            notify: false,
        };
        let mut mon = MonitorState::new(cfg);

        mon.ingest(healthy_sample());
        let h_en = mon.health_summary();
        assert_eq!(h_en.grade, HealthGrade::Excellent);
        assert_eq!(h_en.score, 100);
        assert!(h_en.headline.contains("healthy and stable"));

        let mut stall = healthy_sample();
        stall.target_tcp = ProbeOutcome::success(1066.0);
        mon.ingest(stall);
        assert_eq!(mon.stall_count(), 1);

        mon.ingest(healthy_sample());
        let h_after = mon.health_summary();
        assert_eq!(h_after.grade, HealthGrade::Fair);
        assert!(h_after.headline.contains("1 brief stutter"));

        let report_en = mon.export_markdown_report(&tmp_dir).expect("en report");
        let md_en = std::fs::read_to_string(&report_en).expect("read en report");
        assert!(md_en.contains("NetWatch Network Health & Outage Report"));
        assert!(md_en.contains("Web Connection Packet Loss"));

        mon.toggle_lang();
        assert_eq!(mon.lang, Lang::Tr);
        let h_tr = mon.health_summary();
        assert!(h_tr.headline.contains("kısa takılma"));

        mon.reset_session();
        assert_eq!(mon.state, ConnectionState::Initializing);
        assert_eq!(mon.total_ticks, 0);
        assert_eq!(mon.total_incident_count(), 0);
        assert!(mon.timeline.is_empty());
        assert_eq!(mon.target_stats.total_sent, 0);

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
