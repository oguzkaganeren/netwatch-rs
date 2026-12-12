use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::net::{TcpStream, lookup_host};
use tokio::process::Command;
use tokio::time::timeout;

#[derive(Debug, Clone, Default)]
pub struct WifiInfo {
    pub ssid: Option<String>,
    pub signal_dbm: Option<i32>,
    pub link_quality: Option<u32>,
    pub freq_mhz: Option<u32>,
    pub tx_bitrate: Option<String>,
    pub power_save: Option<bool>,
}

#[derive(Debug, Clone, Default)]
pub struct InterfaceSnapshot {
    pub name: String,
    pub driver: Option<String>,
    pub is_wireless: bool,
    pub operstate: String,
    pub carrier: bool,
    pub carrier_changes: u64,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_dropped: u64,
    pub tx_dropped: u64,
    pub rx_errors: u64,
    pub tx_errors: u64,
    pub gateway: Option<String>,
    pub wifi: Option<WifiInfo>,
}

#[derive(Debug, Clone)]
pub struct ProbeOutcome {
    pub ok: bool,
    pub latency_ms: Option<f64>,
    pub error: Option<String>,
}

impl ProbeOutcome {
    pub fn success(latency_ms: f64) -> Self {
        Self {
            ok: true,
            latency_ms: Some(latency_ms),
            error: None,
        }
    }

    pub fn failure(err: impl Into<String>) -> Self {
        Self {
            ok: false,
            latency_ms: None,
            error: Some(err.into()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TickSample {
    pub iface: InterfaceSnapshot,
    pub gateway: ProbeOutcome,
    pub primary_wan: ProbeOutcome,
    pub secondary_wan: ProbeOutcome,
    pub dns: ProbeOutcome,
    pub target_tcp: ProbeOutcome,
    pub resolved_ip: Option<String>,
}

/// `/proc/net/route` uzerinden varsayilan ag gecidi ve arayuzu okur.
pub fn detect_default_route() -> Option<(String, String)> {
    let content = std::fs::read_to_string("/proc/net/route").ok()?;
    let mut best: Option<(u32, String, String)> = None;

    for line in content.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 8 {
            continue;
        }
        let iface = fields[0];
        let dest = fields[1];
        let gw_hex = fields[2];
        let flags = u32::from_str_radix(fields[3], 16).unwrap_or(0);
        let metric: u32 = fields[6].parse().unwrap_or(u32::MAX);

        // Destination 00000000 ve RTF_UP (0x1) + RTF_GATEWAY (0x2)
        if dest == "00000000" && (flags & 0x3) == 0x3 {
            if let Ok(gw_u32) = u32::from_str_radix(gw_hex, 16) {
                let bytes = gw_u32.to_le_bytes();
                let ip = Ipv4Addr::new(bytes[0], bytes[1], bytes[2], bytes[3]).to_string();
                let should_replace = match &best {
                    None => true,
                    Some((best_metric, _, _)) => metric < *best_metric,
                };
                if should_replace {
                    best = Some((metric, iface.to_string(), ip));
                }
            }
        }
    }

    best.map(|(_, iface, gw)| (iface, gw))
}

/// Varsayilan rota yoksa `/sys/class/net` icinden loopback olmayan ilk uygun arayuzu bulur.
pub fn fallback_interface() -> Option<String> {
    let entries = std::fs::read_dir("/sys/class/net").ok()?;
    let mut candidates: Vec<(i32, String)> = Vec::new();

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "lo"
            || name.starts_with("virbr")
            || name.starts_with("docker")
            || name.starts_with("br-")
            || name.starts_with("veth")
        {
            continue;
        }
        let oper = read_sys_string(&format!("/sys/class/net/{name}/operstate"))
            .unwrap_or_else(|| "unknown".into());
        let priority = if oper == "up" { 0 } else { 1 };
        candidates.push((priority, name));
    }

    candidates.sort();
    candidates.into_iter().next().map(|(_, n)| n)
}

fn read_sys_string(path: &str) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
}

fn read_sys_u64(path: &str) -> u64 {
    read_sys_string(path)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0)
}

/// `/proc/net/wireless` icinden Wi-Fi sinyal gucu (dBm) ve link kalitesini okur.
fn read_proc_wireless(iface: &str) -> (Option<u32>, Option<i32>) {
    let Ok(content) = std::fs::read_to_string("/proc/net/wireless") else {
        return (None, None);
    };
    for line in content.lines().skip(2) {
        let trimmed = line.trim();
        let Some((name_part, rest)) = trimmed.split_once(':') else {
            continue;
        };
        if name_part.trim() != iface {
            continue;
        }
        let cols: Vec<&str> = rest.split_whitespace().collect();
        if cols.len() >= 3 {
            let link_q = cols[1].trim_end_matches('.').parse::<u32>().ok();
            let signal = cols[2]
                .trim_end_matches('.')
                .parse::<f32>()
                .ok()
                .map(|v| {
                    if v > 0.0 {
                        // Bazi suruculer 0..255 dBm offset verir
                        (v as i32) - 256
                    } else {
                        v as i32
                    }
                });
            return (link_q, signal);
        }
    }
    (None, None)
}

/// Fetch SSID, frequency, bitrate, and power_save via `iw`.
pub async fn fetch_iw_details(iface: &str) -> Option<WifiInfo> {
    let link_fut = Command::new("iw")
        .args(["dev", iface, "link"])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output();

    let ps_fut = Command::new("iw")
        .args(["dev", iface, "get", "power_save"])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output();

    let (link_res, ps_res) = tokio::join!(
        timeout(Duration::from_millis(800), link_fut),
        timeout(Duration::from_millis(800), ps_fut)
    );

    let power_save = ps_res
        .ok()
        .and_then(|r| r.ok())
        .filter(|o| o.status.success())
        .and_then(|o| {
            let txt = String::from_utf8_lossy(&o.stdout).to_lowercase();
            if txt.contains("power save: on") {
                Some(true)
            } else if txt.contains("power save: off") {
                Some(false)
            } else {
                None
            }
        });

    let output = link_res.ok()?.ok()?;
    if !output.status.success() {
        return None;
    }

    let text = String::from_utf8_lossy(&output.stdout);
    if text.contains("Not connected") {
        return Some(WifiInfo {
            power_save,
            ..Default::default()
        });
    }

    let mut info = WifiInfo {
        power_save,
        ..Default::default()
    };
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(ssid) = trimmed.strip_prefix("SSID:") {
            info.ssid = Some(ssid.trim().to_string());
        } else if let Some(freq) = trimmed.strip_prefix("freq:") {
            info.freq_mhz = freq
                .trim()
                .split('.')
                .next()
                .and_then(|s| s.parse::<u32>().ok());
        } else if let Some(sig) = trimmed.strip_prefix("signal:") {
            info.signal_dbm = sig
                .trim()
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<i32>().ok());
        } else if let Some(tx) = trimmed.strip_prefix("tx bitrate:") {
            let rate = tx
                .trim()
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .join(" ");
            if !rate.is_empty() {
                info.tx_bitrate = Some(rate);
            }
        }
    }
    Some(info)
}

pub fn read_interface_snapshot(
    preferred_iface: Option<&str>,
    cached_wifi: Option<&WifiInfo>,
) -> InterfaceSnapshot {
    let default_route = detect_default_route();

    let (iface_name, gateway) = match preferred_iface {
        Some(pref) => {
            let gw = default_route
                .as_ref()
                .and_then(|(i, g)| if i == pref { Some(g.clone()) } else { None })
                .or_else(|| default_route.as_ref().map(|(_, g)| g.clone()));
            (pref.to_string(), gw)
        }
        None => match default_route {
            Some((i, g)) => (i, Some(g)),
            None => (
                fallback_interface().unwrap_or_else(|| "none".to_string()),
                None,
            ),
        },
    };

    let base = format!("/sys/class/net/{iface_name}");
    if !Path::new(&base).exists() {
        return InterfaceSnapshot {
            name: iface_name,
            operstate: "missing".to_string(),
            carrier: false,
            gateway,
            ..Default::default()
        };
    }

    let is_wireless = Path::new(&format!("{base}/wireless")).exists();
    let driver = std::fs::read_link(format!("{base}/device/driver"))
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()));
    let operstate = read_sys_string(&format!("{base}/operstate")).unwrap_or_else(|| "unknown".into());
    let carrier = read_sys_string(&format!("{base}/carrier"))
        .map(|s| s == "1")
        .unwrap_or(operstate == "up");
    let carrier_changes = read_sys_u64(&format!("{base}/carrier_changes"));
    let rx_bytes = read_sys_u64(&format!("{base}/statistics/rx_bytes"));
    let tx_bytes = read_sys_u64(&format!("{base}/statistics/tx_bytes"));
    let rx_dropped = read_sys_u64(&format!("{base}/statistics/rx_dropped"));
    let tx_dropped = read_sys_u64(&format!("{base}/statistics/tx_dropped"));
    let rx_errors = read_sys_u64(&format!("{base}/statistics/rx_errors"));
    let tx_errors = read_sys_u64(&format!("{base}/statistics/tx_errors"));

    let wifi = if is_wireless {
        let (link_q, proc_sig) = read_proc_wireless(&iface_name);
        let mut w = cached_wifi.cloned().unwrap_or_default();
        if proc_sig.is_some() {
            w.signal_dbm = proc_sig;
        }
        if link_q.is_some() {
            w.link_quality = link_q;
        }
        Some(w)
    } else {
        None
    };

    InterfaceSnapshot {
        name: iface_name,
        driver,
        is_wireless,
        operstate,
        carrier,
        carrier_changes,
        rx_bytes,
        tx_bytes,
        rx_dropped,
        tx_dropped,
        rx_errors,
        tx_errors,
        gateway,
        wifi,
    }
}

/// Sistem `ping` araciyla root yetkisi gerekmeden tek ICMP paketi gonderir.
pub async fn ping_once(host: &str, timeout_ms: u64) -> ProbeOutcome {
    let wait_secs = ((timeout_ms as f64) / 1000.0).max(0.2);
    let wait_arg = format!("{wait_secs:.2}");
    let hard_timeout = Duration::from_millis(timeout_ms + 300);

    let start = Instant::now();
    let cmd_fut = Command::new("ping")
        .args(["-n", "-c", "1", "-W", &wait_arg, host])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();

    let output = match timeout(hard_timeout, cmd_fut).await {
        Ok(Ok(out)) => out,
        Ok(Err(e)) => return ProbeOutcome::failure(format!("ping error: {e}")),
        Err(_) => return ProbeOutcome::failure("timeout"),
    };

    if output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let rtt = parse_ping_rtt(&stdout).unwrap_or_else(|| start.elapsed().as_secs_f64() * 1000.0);
        ProbeOutcome::success(rtt)
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if !stderr.is_empty() {
            ProbeOutcome::failure(stderr)
        } else {
            ProbeOutcome::failure("no reply")
        }
    }
}

fn parse_ping_rtt(stdout: &str) -> Option<f64> {
    for token in stdout.split_whitespace() {
        if let Some(val) = token.strip_prefix("time=") {
            if let Ok(ms) = val.parse::<f64>() {
                return Some(ms);
            }
        }
    }
    None
}

/// DNS cozumleme testi + cozulen adresleri dondurur.
pub async fn probe_dns(host: &str, port: u16, timeout_ms: u64) -> (ProbeOutcome, Vec<SocketAddr>) {
    let start = Instant::now();
    let fut = lookup_host((host, port));
    match timeout(Duration::from_millis(timeout_ms), fut).await {
        Ok(Ok(addrs)) => {
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            let list: Vec<SocketAddr> = addrs.collect();
            if list.is_empty() {
                (ProbeOutcome::failure("empty DNS reply"), list)
            } else {
                (ProbeOutcome::success(ms), list)
            }
        }
        Ok(Err(e)) => (ProbeOutcome::failure(format!("DNS: {e}")), Vec::new()),
        Err(_) => (ProbeOutcome::failure("DNS timeout"), Vec::new()),
    }
}

/// Direct TCP handshake probe to general web endpoint.
pub async fn probe_tcp(addrs: &[SocketAddr], timeout_ms: u64) -> ProbeOutcome {
    if addrs.is_empty() {
        return ProbeOutcome::failure("unresolved IP");
    }

    let target_addr = addrs
        .iter()
        .find(|a| a.is_ipv4())
        .copied()
        .unwrap_or(addrs[0]);

    let start = Instant::now();
    match timeout(Duration::from_millis(timeout_ms), TcpStream::connect(target_addr)).await {
        Ok(Ok(stream)) => {
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            drop(stream);
            ProbeOutcome::success(ms)
        }
        Ok(Err(e)) => ProbeOutcome::failure(format!("TCP: {e}")),
        Err(_) => ProbeOutcome::failure("TCP timeout"),
    }
}

/// Run all layer probes in parallel for a single monitoring tick.
pub async fn run_probe_tick(
    preferred_iface: Option<&str>,
    cached_wifi: Option<&WifiInfo>,
    primary_wan: &str,
    secondary_wan: &str,
    target_host: &str,
    target_port: u16,
    timeout_ms: u64,
    last_known_addrs: &[SocketAddr],
) -> (TickSample, Vec<SocketAddr>) {
    let iface = read_interface_snapshot(preferred_iface, cached_wifi);

    let gw_fut = async {
        match iface.gateway.as_deref() {
            Some(gw) => ping_once(gw, timeout_ms).await,
            None => ProbeOutcome::failure("no default gateway"),
        }
    };

    let p1_fut = ping_once(primary_wan, timeout_ms);
    let p2_fut = ping_once(secondary_wan, timeout_ms);
    let dns_fut = probe_dns(target_host, target_port, timeout_ms);

    let (gateway, primary_wan_res, secondary_wan_res, (dns_res, resolved_addrs)) =
        tokio::join!(gw_fut, p1_fut, p2_fut, dns_fut);

    // DNS basarisiz olsa bile son bilinen IP ile TCP dene ki sorunun yalnizca DNS olup olmadigi netlessin!
    let effective_addrs = if !resolved_addrs.is_empty() {
        resolved_addrs.clone()
    } else {
        last_known_addrs.to_vec()
    };

    let target_tcp = probe_tcp(&effective_addrs, timeout_ms).await;
    let resolved_ip = effective_addrs
        .iter()
        .find(|a| a.is_ipv4())
        .or_else(|| effective_addrs.first())
        .map(|a| a.ip().to_string());

    let sample = TickSample {
        iface,
        gateway,
        primary_wan: primary_wan_res,
        secondary_wan: secondary_wan_res,
        dns: dns_res,
        target_tcp,
        resolved_ip,
    };

    (sample, resolved_addrs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_iputils_ping_rtt() {
        let sample = "PING 1.1.1.1 (1.1.1.1) 56(84) bytes of data.\n64 bytes from 1.1.1.1: icmp_seq=1 ttl=57 time=14.8 ms\n";
        assert_eq!(parse_ping_rtt(sample), Some(14.8));
    }

    #[test]
    fn parses_sub_ms_ping_rtt() {
        let sample = "64 bytes from 192.168.1.1: icmp_seq=1 ttl=64 time=0.412 ms";
        assert_eq!(parse_ping_rtt(sample), Some(0.412));
    }
}
