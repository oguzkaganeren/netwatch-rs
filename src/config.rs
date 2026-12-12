use crate::i18n::Lang;
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser, Debug, Clone)]
#[command(
    name = "netwatch",
    version,
    about = "Real-time network health monitor and outage reporter for CachyOS / Linux"
)]
pub struct Config {
    /// UI language (en or tr)
    #[arg(long, value_enum, default_value_t = Lang::En)]
    pub lang: Lang,

    /// General web host for DNS & HTTPS/TCP reachability checks
    #[arg(short, long, default_value = "cloudflare.com")]
    pub target: String,

    /// Target TCP port
    #[arg(short = 'P', long, default_value_t = 443)]
    pub port: u16,

    /// Probe interval in milliseconds
    #[arg(short, long, default_value_t = 1000)]
    pub interval_ms: u64,

    /// Probe timeout in milliseconds
    #[arg(short = 'T', long, default_value_t = 1500)]
    pub timeout_ms: u64,

    /// High latency warning threshold (ms)
    #[arg(long, default_value_t = 150.0)]
    pub high_latency_ms: f64,

    /// Micro-outage / stall recording threshold (ms)
    #[arg(long, default_value_t = 400.0)]
    pub stall_ms: f64,

    /// Primary public WAN ping target
    #[arg(long, default_value = "1.1.1.1")]
    pub primary_ping: String,

    /// Secondary public WAN ping target
    #[arg(long, default_value = "8.8.8.8")]
    pub secondary_ping: String,

    /// Network interface to monitor (default: auto-detect)
    #[arg(long)]
    pub interface: Option<String>,

    /// Persistent event log file path (JSONL)
    #[arg(short, long)]
    pub log: Option<PathBuf>,

    /// Send desktop notifications (notify-send) on drops and stalls
    #[arg(short, long, default_value_t = false)]
    pub notify: bool,
}

impl Config {
    pub fn resolved_log_path(&self) -> PathBuf {
        if let Some(ref path) = self.log {
            return path.clone();
        }
        if let Ok(home) = std::env::var("HOME") {
            PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("netwatch")
                .join("events.jsonl")
        } else {
            PathBuf::from("netwatch-events.jsonl")
        }
    }
}
