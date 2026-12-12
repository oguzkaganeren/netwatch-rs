# NetWatch — Real-Time Network Health Monitor & Outage Reporter

A lightweight Rust + `ratatui` terminal application for CachyOS / Linux that continuously monitors your network across all layers, translates issues into a **plain-language Network Health summary** anyone can understand, and logs every drop or brief stutter (stall) for diagnosis.

## Features

- **Plain-Language Network Health Panel**: Shows a clear health score (`0–100`), status badge (`HEALTHY`, `MINOR ISSUES`, `UNSTABLE`, `PROBLEM NOW`), Wi-Fi signal quality in simple terms, and actionable advice — no networking knowledge required.
- **Multi-Layer Probes (Parallel, Every Second)**:
  1. **Adapter / Physical Link** (`/sys/class/net`, `/proc/net/wireless`, `iw`): driver name, link state, `carrier_changes`, RX/TX speed & packet drop counters, Wi-Fi signal, frequency, bitrate, and **Wi-Fi Power Save** detection.
  2. **Router / Local Gateway**: auto-detected via `/proc/net/route`.
  3. **Public Internet (WAN)**: `1.1.1.1` (Cloudflare) & `8.8.8.8` (Google).
  4. **DNS Resolution**: measures system DNS lookup latency and isolates pure DNS failures.
  5. **General Web (HTTPS / TCP:443)**: tests real TCP connectivity (default `cloudflare.com:443`, configurable via `--target`).
- **Full Drops & Micro-Stalls**: Records both full disconnects and brief packet-loss / latency spikes (`>= 400 ms` by default) with a per-layer latency snapshot (`GW / 1.1 / 8.8 / DNS / Web`).
- **Bilingual UI (English default, Turkish option)**: Start in English by default, pass `--lang tr` for Turkish, or press **`l`** anytime inside the app to switch live between **EN** and **TR**.
- **Interactive DNS Benchmark & Switcher (`4:DNS`)**: Benchmarks 16 popular public DNS providers (AdGuard, AdGuard Family, Cisco OpenDNS, Cloudflare, Cloudflare Malware/Family, DNS.Watch, FFMUC, GCore, Google, Quad9, Yandex/Family/Malware, AliDNS, DNSPod) plus **Custom** and **DHCP (automatic)** using real UDP:53 DNS queries, displays live latency bars, and lets you activate any provider immediately via NetworkManager (`nmcli`).
- **Reporting & Alerts**: Auto-logs incidents to `~/.local/share/netwatch/events.jsonl`, exports full Markdown reports with **`e`**, and supports desktop notifications via `notify-send` (`--notify` / **`n`**).

## Build & Run (CachyOS / Linux)

```bash
# Run in release mode (English default):
cargo run --release

# Start directly in Turkish with desktop notifications:
cargo run --release -- --lang tr --notify

# Install permanently to ~/.cargo/bin/netwatch:
cargo install --path .
netwatch
```

### Useful CLI Options

```bash
# Switch language at launch (en | tr):
netwatch --lang tr

# Enable desktop notifications (notify-send):
netwatch --notify

# Custom web check target, 500ms interval, and 300ms stall threshold:
netwatch --target google.com --interval-ms 500 --stall-ms 300 --notify

# Monitor a specific network interface:
netwatch --interface wlan0

# View all options:
netwatch --help
```

## Keybindings

| Key | Action |
|---|---|
| `Tab` or `1` / `2` / `3` / `4` | Switch views (`Live` / `Report` / `Logs` / `DNS`) |
| `Enter` *(in DNS tab)* | Activate the selected DNS provider (or enter Custom IPs) |
| `r` / `s` *(in DNS tab)* | Re-benchmark all DNS servers / toggle sort by fastest |
| `l` | Switch language live (`EN` ↔ `TR`) |
| `↑` / `↓` or `j` / `k` | Scroll tables and logs |
| `p` | Pause / resume monitoring |
| `e` | Export Markdown report (`netwatch-report-*.md`) |
| `n` | Toggle desktop notifications (`notify-send`) |
| `r` (or `c` / `R`) | Reset session (stats, charts, logs, and DNS benchmark results) |
| `q` / `Esc` | Quit |
