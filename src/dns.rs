use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::process::Command;
use tokio::time::timeout;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DnsKind {
    Preset {
        primary: &'static str,
        secondary: &'static str,
    },
    Custom,
    Dhcp,
}

#[derive(Debug, Clone)]
pub struct DnsEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: DnsKind,
    pub custom_servers: Vec<String>,
    pub last_ms: Option<f64>,
    pub min_ms: Option<f64>,
    pub avg_ms: Option<f64>,
    pub sent: u32,
    pub ok: u32,
    pub testing: bool,
}

impl DnsEntry {
    pub fn servers_display(&self, dhcp_ips: &[String]) -> String {
        match &self.kind {
            DnsKind::Preset { primary, secondary } => format!("{primary}, {secondary}"),
            DnsKind::Custom => {
                if self.custom_servers.is_empty() {
                    "Enter custom IP...".to_string()
                } else {
                    self.custom_servers.join(", ")
                }
            }
            DnsKind::Dhcp => {
                if dhcp_ips.is_empty() {
                    "Automatic (Router / DHCP)".to_string()
                } else {
                    format!("Auto ({})", dhcp_ips.join(", "))
                }
            }
        }
    }

    pub fn primary_ip(&self, dhcp_ips: &[String]) -> Option<Ipv4Addr> {
        match &self.kind {
            DnsKind::Preset { primary, .. } => primary.parse().ok(),
            DnsKind::Custom => self.custom_servers.first().and_then(|s| s.parse().ok()),
            DnsKind::Dhcp => dhcp_ips.first().and_then(|s| s.parse().ok()),
        }
    }

    pub fn loss_percent(&self) -> f64 {
        if self.sent == 0 {
            0.0
        } else {
            ((self.sent - self.ok) as f64 / self.sent as f64) * 100.0
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SystemDnsState {
    pub connection_name: Option<String>,
    pub device_name: Option<String>,
    pub configured_dns: Vec<String>,
    pub ignore_auto_dns: bool,
    pub effective_dns: Vec<String>,
}

impl SystemDnsState {
    pub fn is_dhcp(&self) -> bool {
        !self.ignore_auto_dns && self.configured_dns.is_empty()
    }

    pub fn matches_entry(&self, entry: &DnsEntry) -> bool {
        match &entry.kind {
            DnsKind::Dhcp => self.is_dhcp(),
            DnsKind::Preset { primary, secondary } => {
                !self.is_dhcp()
                    && self
                        .configured_dns
                        .first()
                        .is_some_and(|ip| ip == primary)
                    && (self.configured_dns.len() == 1
                        || self
                            .configured_dns
                            .get(1)
                            .is_some_and(|ip| ip == secondary))
            }
            DnsKind::Custom => {
                !self.is_dhcp()
                    && !self.configured_dns.is_empty()
                    && !default_dns_entries().iter().any(|e| {
                        matches!(e.kind, DnsKind::Preset { .. }) && self.matches_entry(e)
                    })
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct DnsBenchUpdate {
    pub id: &'static str,
    pub samples_ms: Vec<Option<f64>>,
}

#[derive(Debug, Clone)]
pub struct DnsApplyResult {
    pub success: bool,
    pub message: String,
    pub system_state: Option<SystemDnsState>,
}

pub fn default_dns_entries() -> Vec<DnsEntry> {
    let presets: &[(&'static str, &'static str, DnsKind)] = &[
        (
            "adguard",
            "AdGuard",
            DnsKind::Preset {
                primary: "94.140.14.14",
                secondary: "94.140.15.15",
            },
        ),
        (
            "adguard_family",
            "AdGuard Family Protection",
            DnsKind::Preset {
                primary: "94.140.14.15",
                secondary: "94.140.15.16",
            },
        ),
        (
            "opendns",
            "Cisco Umbrella (OpenDNS)",
            DnsKind::Preset {
                primary: "208.67.222.222",
                secondary: "208.67.220.220",
            },
        ),
        (
            "cloudflare",
            "Cloudflare",
            DnsKind::Preset {
                primary: "1.1.1.1",
                secondary: "1.0.0.1",
            },
        ),
        (
            "cloudflare_family",
            "Cloudflare Malware and adult content blocking",
            DnsKind::Preset {
                primary: "1.1.1.3",
                secondary: "1.0.0.3",
            },
        ),
        (
            "cloudflare_malware",
            "Cloudflare Malware blocking",
            DnsKind::Preset {
                primary: "1.1.1.2",
                secondary: "1.0.0.2",
            },
        ),
        (
            "dnswatch",
            "DNS.Watch",
            DnsKind::Preset {
                primary: "84.200.69.80",
                secondary: "84.200.70.40",
            },
        ),
        (
            "ffmuc",
            "FFMUC DNS / Freie Netze Muenchen e.V.",
            DnsKind::Preset {
                primary: "5.1.66.255",
                secondary: "185.150.99.255",
            },
        ),
        (
            "gcore",
            "GCore",
            DnsKind::Preset {
                primary: "95.85.95.85",
                secondary: "2.56.220.2",
            },
        ),
        (
            "google",
            "Google",
            DnsKind::Preset {
                primary: "8.8.8.8",
                secondary: "8.8.4.4",
            },
        ),
        (
            "quad9",
            "Quad9",
            DnsKind::Preset {
                primary: "9.9.9.9",
                secondary: "149.112.112.112",
            },
        ),
        (
            "yandex",
            "Yandex",
            DnsKind::Preset {
                primary: "77.88.8.8",
                secondary: "77.88.8.1",
            },
        ),
        (
            "yandex_family",
            "Yandex Malware and adult content blocking",
            DnsKind::Preset {
                primary: "77.88.8.7",
                secondary: "77.88.8.3",
            },
        ),
        (
            "yandex_malware",
            "Yandex Malware blocking",
            DnsKind::Preset {
                primary: "77.88.8.88",
                secondary: "77.88.8.2",
            },
        ),
        (
            "alidns",
            "AliDNS (Alibaba)",
            DnsKind::Preset {
                primary: "223.5.5.5",
                secondary: "223.6.6.6",
            },
        ),
        (
            "dnspod",
            "DNSPod (Tencent)",
            DnsKind::Preset {
                primary: "119.29.29.29",
                secondary: "182.254.116.116",
            },
        ),
        ("custom", "Custom", DnsKind::Custom),
        ("dhcp", "DHCP (automatic)", DnsKind::Dhcp),
    ];

    presets
        .iter()
        .map(|(id, name, kind)| DnsEntry {
            id,
            name,
            kind: kind.clone(),
            custom_servers: Vec::new(),
            last_ms: None,
            min_ms: None,
            avg_ms: None,
            sent: 0,
            ok: 0,
            testing: false,
        })
        .collect()
}

pub struct DnsManagerState {
    pub entries: Vec<DnsEntry>,
    pub system: SystemDnsState,
    pub selected_idx: usize,
    pub sort_by_latency: bool,
    pub benchmarking: bool,
    pub applying: bool,
    pub custom_modal_open: bool,
    pub custom_input: String,
    pub custom_error: Option<String>,
    pub has_benchmarked: bool,
}

impl Default for DnsManagerState {
    fn default() -> Self {
        Self {
            entries: default_dns_entries(),
            system: SystemDnsState::default(),
            selected_idx: 0,
            sort_by_latency: false,
            benchmarking: false,
            applying: false,
            custom_modal_open: false,
            custom_input: String::new(),
            custom_error: None,
            has_benchmarked: false,
        }
    }
}

impl DnsManagerState {
    pub fn ordered_indices(&self) -> Vec<usize> {
        let mut idxs: Vec<usize> = (0..self.entries.len()).collect();
        if self.sort_by_latency {
            idxs.sort_by(|&a, &b| {
                let ea = &self.entries[a];
                let eb = &self.entries[b];
                // Keep Custom and DHCP at the bottom when sorting by speed
                let rank = |e: &DnsEntry| match e.kind {
                    DnsKind::Preset { .. } => 0,
                    DnsKind::Dhcp => 1,
                    DnsKind::Custom => 2,
                };
                let ra = rank(ea);
                let rb = rank(eb);
                if ra != rb {
                    return ra.cmp(&rb);
                }
                match (ea.avg_ms, eb.avg_ms) {
                    (Some(ma), Some(mb)) => ma.total_cmp(&mb),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => a.cmp(&b),
                }
            });
        }
        idxs
    }

    pub fn selected_entry(&self) -> Option<&DnsEntry> {
        let ordered = self.ordered_indices();
        ordered
            .get(self.selected_idx)
            .and_then(|&idx| self.entries.get(idx))
    }

    pub fn fastest_preset(&self) -> Option<(&DnsEntry, f64)> {
        self.entries
            .iter()
            .filter(|e| matches!(e.kind, DnsKind::Preset { .. }))
            .filter_map(|e| e.avg_ms.map(|ms| (e, ms)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    pub fn active_provider_label(&self) -> String {
        if self.system.connection_name.is_none() {
            return "-".to_string();
        }
        if let Some(entry) = self.entries.iter().find(|e| self.system.matches_entry(e)) {
            if matches!(entry.kind, DnsKind::Custom) && !self.system.configured_dns.is_empty() {
                return format!("Custom ({})", self.system.configured_dns.join(", "));
            }
            if matches!(entry.kind, DnsKind::Dhcp) && !self.system.effective_dns.is_empty() {
                return format!(
                    "DHCP (automatic) [{}]",
                    self.system.effective_dns.join(", ")
                );
            }
            return format!(
                "{} ({})",
                entry.name,
                entry.servers_display(&self.system.effective_dns)
            );
        }
        if !self.system.effective_dns.is_empty() {
            self.system.effective_dns.join(", ")
        } else {
            "-".to_string()
        }
    }

    pub fn apply_system_state(&mut self, sys: SystemDnsState) {
        // Populate Custom entry servers if system has a custom DNS set
        let is_custom = !sys.is_dhcp()
            && !sys.configured_dns.is_empty()
            && !self
                .entries
                .iter()
                .any(|e| matches!(e.kind, DnsKind::Preset { .. }) && sys.matches_entry(e));
        if is_custom {
            if let Some(custom) = self.entries.iter_mut().find(|e| e.id == "custom") {
                custom.custom_servers = sys.configured_dns.clone();
            }
        }
        self.system = sys;
    }

    pub fn apply_bench_update(&mut self, upd: DnsBenchUpdate) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == upd.id) {
            entry.testing = false;
            entry.sent = upd.samples_ms.len() as u32;
            let mut ok_vals = Vec::new();
            for s in upd.samples_ms {
                if let Some(ms) = s {
                    ok_vals.push(ms);
                }
            }
            entry.ok = ok_vals.len() as u32;
            if ok_vals.is_empty() {
                entry.last_ms = None;
                entry.min_ms = None;
                entry.avg_ms = None;
            } else {
                entry.last_ms = ok_vals.last().copied();
                entry.min_ms = ok_vals.iter().copied().reduce(f64::min);
                entry.avg_ms = Some(ok_vals.iter().sum::<f64>() / ok_vals.len() as f64);
            }
        }
    }

    pub fn reset_benchmarks(&mut self) {
        for entry in &mut self.entries {
            entry.last_ms = None;
            entry.min_ms = None;
            entry.avg_ms = None;
            entry.sent = 0;
            entry.ok = 0;
            entry.testing = false;
        }
        self.benchmarking = false;
        self.has_benchmarked = false;
        self.sort_by_latency = false;
        self.selected_idx = 0;
    }
}

/// Build a minimal RFC 1035 DNS A-record query packet (UDP:53).
fn build_dns_query(tx_id: u16, domain: &str) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(64);
    pkt.extend_from_slice(&tx_id.to_be_bytes());
    pkt.extend_from_slice(&[0x01, 0x00]); // Standard query, RD=1
    pkt.extend_from_slice(&[0x00, 0x01]); // QDCOUNT=1
    pkt.extend_from_slice(&[0x00, 0x00]); // ANCOUNT=0
    pkt.extend_from_slice(&[0x00, 0x00]); // NSCOUNT=0
    pkt.extend_from_slice(&[0x00, 0x00]); // ARCOUNT=0

    for label in domain.split('.') {
        if label.is_empty() || label.len() > 63 {
            continue;
        }
        pkt.push(label.len() as u8);
        pkt.extend_from_slice(label.as_bytes());
    }
    pkt.push(0x00); // Root terminator
    pkt.extend_from_slice(&[0x00, 0x01]); // QTYPE=A
    pkt.extend_from_slice(&[0x00, 0x01]); // QCLASS=IN
    pkt
}

/// Perform a single real UDP:53 DNS query directly to `server_ip` and return latency in ms.
pub async fn probe_dns_server_once(
    server_ip: Ipv4Addr,
    domain: &str,
    tx_id: u16,
    timeout_ms: u64,
) -> Option<f64> {
    let socket = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    let target = SocketAddr::new(IpAddr::V4(server_ip), 53);
    socket.connect(target).await.ok()?;

    let query = build_dns_query(tx_id, domain);
    let mut resp = [0u8; 512];
    let start = Instant::now();

    timeout(Duration::from_millis(timeout_ms), async {
        socket.send(&query).await.ok()?;
        let n = socket.recv(&mut resp).await.ok()?;
        if n >= 12 && resp[0] == query[0] && resp[1] == query[1] && (resp[2] & 0x80) != 0 {
            Some(start.elapsed().as_secs_f64() * 1000.0)
        } else {
            None
        }
    })
    .await
    .ok()
    .flatten()
}

/// Benchmark a single DNS server with `rounds` real UDP:53 queries.
pub async fn benchmark_dns_server(
    id: &'static str,
    server_ip: Ipv4Addr,
    domain: &str,
    rounds: usize,
    timeout_ms: u64,
) -> DnsBenchUpdate {
    let mut samples = Vec::with_capacity(rounds);
    let base_id = (server_ip.octets()[2] as u16) << 8 | (server_ip.octets()[3] as u16);
    for r in 0..rounds {
        let tx_id = base_id.wrapping_add(r as u16).wrapping_add(0x4200);
        let res = probe_dns_server_once(server_ip, domain, tx_id, timeout_ms).await;
        samples.push(res);
    }
    DnsBenchUpdate {
        id,
        samples_ms: samples,
    }
}

/// Parse user-entered comma/space-separated IPv4 list for Custom DNS.
pub fn parse_custom_dns_ips(input: &str) -> Result<Vec<String>, String> {
    let tokens: Vec<&str> = input
        .split(|c: char| c == ',' || c.is_whitespace() || c == ';')
        .filter(|s| !s.is_empty())
        .collect();
    if tokens.is_empty() {
        return Err("Enter at least one IPv4 address (e.g. 1.1.1.1)".into());
    }
    if tokens.len() > 3 {
        return Err("Enter at most 3 DNS IPv4 addresses".into());
    }
    let mut out = Vec::with_capacity(tokens.len());
    for tok in tokens {
        match tok.parse::<Ipv4Addr>() {
            Ok(ip) => out.push(ip.to_string()),
            Err(_) => return Err(format!("Invalid IPv4 address: {tok}")),
        }
    }
    Ok(out)
}

/// Read current active NetworkManager connection and its DNS configuration.
pub async fn detect_system_dns(preferred_iface: Option<&str>) -> SystemDnsState {
    let mut state = SystemDnsState::default();

    let out = match timeout(
        Duration::from_millis(1500),
        Command::new("nmcli")
            .args(["-t", "-f", "NAME,DEVICE", "connection", "show", "--active"])
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output(),
    )
    .await
    {
        Ok(Ok(o)) if o.status.success() => o,
        _ => return state,
    };

    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut chosen: Option<(String, String)> = None;
    for line in stdout.lines() {
        let Some((name, dev)) = line.rsplit_once(':') else {
            continue;
        };
        if dev.is_empty() || dev == "lo" || dev.starts_with("virbr") || dev.starts_with("docker") {
            continue;
        }
        if let Some(pref) = preferred_iface {
            if dev == pref {
                chosen = Some((name.replace("\\:", ":"), dev.to_string()));
                break;
            }
        }
        if chosen.is_none() {
            chosen = Some((name.replace("\\:", ":"), dev.to_string()));
        }
    }

    let Some((conn_name, dev_name)) = chosen else {
        return state;
    };
    state.connection_name = Some(conn_name.clone());
    state.device_name = Some(dev_name);

    let detail_out = match timeout(
        Duration::from_millis(1500),
        Command::new("nmcli")
            .args([
                "-t",
                "-f",
                "ipv4.dns,ipv4.ignore-auto-dns,IP4.DNS",
                "connection",
                "show",
                &conn_name,
            ])
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output(),
    )
    .await
    {
        Ok(Ok(o)) if o.status.success() => o,
        _ => return state,
    };

    let text = String::from_utf8_lossy(&detail_out.stdout);
    for line in text.lines() {
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let val = val.trim();
        if key == "ipv4.dns" && !val.is_empty() {
            for ip in val.split([',', ' ']).filter(|s| !s.is_empty()) {
                state.configured_dns.push(ip.trim().to_string());
            }
        } else if key == "ipv4.ignore-auto-dns" {
            state.ignore_auto_dns = val.eq_ignore_ascii_case("yes");
        } else if key.starts_with("IP4.DNS") && !val.is_empty() {
            state.effective_dns.push(val.to_string());
        }
    }

    state
}

/// Apply the chosen DNS servers (or revert to DHCP automatic) via NetworkManager (`nmcli`).
pub async fn apply_system_dns(
    preferred_iface: Option<&str>,
    provider_name: String,
    servers: Option<Vec<String>>, // None = DHCP automatic
) -> DnsApplyResult {
    let sys = detect_system_dns(preferred_iface).await;
    let Some(conn_name) = sys.connection_name.clone() else {
        return DnsApplyResult {
            success: false,
            message: "No active NetworkManager connection found".to_string(),
            system_state: Some(sys),
        };
    };

    let mut args = vec!["connection".to_string(), "modify".to_string(), conn_name.clone()];
    match &servers {
        Some(ips) if !ips.is_empty() => {
            args.push("ipv4.dns".into());
            args.push(ips.join(" "));
            args.push("ipv4.ignore-auto-dns".into());
            args.push("yes".into());
        }
        _ => {
            args.push("ipv4.dns".into());
            args.push(String::new());
            args.push("ipv4.ignore-auto-dns".into());
            args.push("no".into());
        }
    }

    let mod_out = Command::new("nmcli")
        .args(&args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await;

    match mod_out {
        Ok(o) if o.status.success() => {}
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
            return DnsApplyResult {
                success: false,
                message: if err.is_empty() {
                    "nmcli modify failed".into()
                } else {
                    err
                },
                system_state: Some(sys),
            };
        }
        Err(e) => {
            return DnsApplyResult {
                success: false,
                message: format!("nmcli error: {e}"),
                system_state: Some(sys),
            };
        }
    }

    // Apply live without disconnecting Wi-Fi if possible (`nmcli device reapply`)
    let mut applied_ok = false;
    if let Some(ref dev) = sys.device_name {
        if let Ok(Ok(o)) = timeout(
            Duration::from_secs(5),
            Command::new("nmcli")
                .args(["device", "reapply", dev])
                .env("LC_ALL", "C")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .output(),
        )
        .await
        {
            applied_ok = o.status.success();
        }
    }

    if !applied_ok {
        let up_res = timeout(
            Duration::from_secs(8),
            Command::new("nmcli")
                .args(["connection", "up", &conn_name])
                .env("LC_ALL", "C")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .output(),
        )
        .await;
        if let Ok(Ok(o)) = up_res {
            if !o.status.success() {
                let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                return DnsApplyResult {
                    success: false,
                    message: if err.is_empty() {
                        "nmcli connection up failed".into()
                    } else {
                        err
                    },
                    system_state: Some(detect_system_dns(preferred_iface).await),
                };
            }
        }
    }

    // Flush systemd-resolved cache if active (best-effort)
    let _ = Command::new("resolvectl")
        .arg("flush-caches")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .await;

    let refreshed = detect_system_dns(preferred_iface).await;
    let desc = match servers {
        Some(ips) => format!("{} ({})", provider_name, ips.join(", ")),
        None => "DHCP (automatic)".to_string(),
    };

    DnsApplyResult {
        success: true,
        message: desc,
        system_state: Some(refreshed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_dns_query_packet() {
        let pkt = build_dns_query(0x1234, "cloudflare.com");
        assert_eq!(pkt[0], 0x12);
        assert_eq!(pkt[1], 0x34);
        assert_eq!(pkt[2], 0x01); // RD=1
        assert_eq!(pkt[5], 0x01); // QDCOUNT=1
        // Labels: 10 "cloudflare" 3 "com" 0
        assert_eq!(pkt[12], 10);
        assert_eq!(&pkt[13..23], b"cloudflare");
        assert_eq!(pkt[23], 3);
        assert_eq!(&pkt[24..27], b"com");
        assert_eq!(pkt[27], 0);
    }

    #[test]
    fn parses_custom_dns_inputs() {
        assert_eq!(
            parse_custom_dns_ips("1.1.1.1, 9.9.9.9").unwrap(),
            vec!["1.1.1.1", "9.9.9.9"]
        );
        assert_eq!(parse_custom_dns_ips("8.8.8.8").unwrap(), vec!["8.8.8.8"]);
        assert!(parse_custom_dns_ips("not-an-ip").is_err());
        assert!(parse_custom_dns_ips("   ").is_err());
    }

    #[test]
    fn has_all_18_dns_entries_and_matches_active_state() {
        let entries = default_dns_entries();
        assert_eq!(entries.len(), 18);

        let sys_cf = SystemDnsState {
            connection_name: Some("HomeWiFi".into()),
            device_name: Some("wlan0".into()),
            configured_dns: vec!["1.1.1.1".into(), "1.0.0.1".into()],
            ignore_auto_dns: true,
            effective_dns: vec!["1.1.1.1".into(), "1.0.0.1".into()],
        };
        let cf = entries.iter().find(|e| e.id == "cloudflare").unwrap();
        let dhcp = entries.iter().find(|e| e.id == "dhcp").unwrap();
        assert!(sys_cf.matches_entry(cf));
        assert!(!sys_cf.matches_entry(dhcp));
    }
}
