use crate::monitor::{ConnectionState, LogSeverity, OutageCause};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum, Serialize, Deserialize)]
pub enum Lang {
    #[default]
    En,
    Tr,
}

impl Lang {
    pub fn toggle(self) -> Self {
        match self {
            Self::En => Self::Tr,
            Self::Tr => Self::En,
        }
    }
}

pub struct Strings {
    pub lang: Lang,
}

impl Strings {
    pub fn new(lang: Lang) -> Self {
        Self { lang }
    }

    pub fn state_label(&self, st: ConnectionState) -> &'static str {
        match (self.lang, st) {
            (Lang::En, ConnectionState::Initializing) => "STARTING",
            (Lang::En, ConnectionState::Online) => "ONLINE",
            (Lang::En, ConnectionState::Degraded) => "UNSTABLE",
            (Lang::En, ConnectionState::Offline) => "OFFLINE",
            (Lang::Tr, ConnectionState::Initializing) => "BAŞLATILIYOR",
            (Lang::Tr, ConnectionState::Online) => "ÇEVRİMİÇİ",
            (Lang::Tr, ConnectionState::Degraded) => "DALGALI",
            (Lang::Tr, ConnectionState::Offline) => "KOPMA VAR",
        }
    }

    pub fn cause_kind_tag(&self, cause: OutageCause) -> &'static str {
        match (self.lang, cause.is_stall()) {
            (Lang::En, true) => "STALL",
            (Lang::En, false) => "DROP",
            (Lang::Tr, true) => "TAKILMA",
            (Lang::Tr, false) => "KOPMA",
        }
    }

    pub fn cause_label(&self, cause: OutageCause) -> &'static str {
        match (self.lang, cause) {
            (Lang::En, OutageCause::LinkDown) => "Network Adapter / Link Down",
            (Lang::En, OutageCause::GatewayUnreachable) => "Router / Local Network Drop",
            (Lang::En, OutageCause::WanOutage) => "Internet / ISP Outage",
            (Lang::En, OutageCause::DnsFailure) => "DNS Resolution Failure",
            (Lang::En, OutageCause::TargetUnreachable) => "Web Service Unreachable",
            (Lang::En, OutageCause::LocalStall) => "Local Wi-Fi / Router Stall",
            (Lang::En, OutageCause::WanStall) => "Internet / ISP Packet Loss",
            (Lang::En, OutageCause::DnsStall) => "DNS Slowdown / Stall",
            (Lang::En, OutageCause::TargetStall) => "Web Connection Packet Loss",

            (Lang::Tr, OutageCause::LinkDown) => "Ağ Kartı / Link Koptu",
            (Lang::Tr, OutageCause::GatewayUnreachable) => "Router / Yerel Ağ Kopması",
            (Lang::Tr, OutageCause::WanOutage) => "İnternet / ISS Kopması",
            (Lang::Tr, OutageCause::DnsFailure) => "DNS Çözümleme Hatası",
            (Lang::Tr, OutageCause::TargetUnreachable) => "Web Servisi Erişilemiyor",
            (Lang::Tr, OutageCause::LocalStall) => "Yerel Ağ / Wi-Fi Takılması",
            (Lang::Tr, OutageCause::WanStall) => "İnternet / ISS Paket Kaybı",
            (Lang::Tr, OutageCause::DnsStall) => "DNS Gecikmesi / Takılma",
            (Lang::Tr, OutageCause::TargetStall) => "Web Bağlantısı Paket Kaybı",
        }
    }

    pub fn cause_hint(&self, cause: OutageCause) -> &'static str {
        match (self.lang, cause) {
            (Lang::En, OutageCause::LinkDown) => {
                "Wi-Fi or Ethernet disconnected from this computer (cable or driver reset)."
            }
            (Lang::En, OutageCause::GatewayUnreachable) => {
                "Cannot reach your router/modem — check Wi-Fi signal, cable, or restart the router."
            }
            (Lang::En, OutageCause::WanOutage) => {
                "Your router responds, but external internet (1.1.1.1 & 8.8.8.8) is down (ISP/modem issue)."
            }
            (Lang::En, OutageCause::DnsFailure) => {
                "Internet works by IP, but domain names fail to resolve (DNS server issue)."
            }
            (Lang::En, OutageCause::TargetUnreachable) => {
                "Internet & DNS work, only the HTTPS test endpoint failed to connect."
            }
            (Lang::En, OutageCause::LocalStall) => {
                "Router ping spiked too — check Wi-Fi power saving, background scanning, or router load."
            }
            (Lang::En, OutageCause::WanStall) => {
                "Router is fine, but packets dropped on the internet side (ISP or modem bufferbloat)."
            }
            (Lang::En, OutageCause::DnsStall) => {
                "Router and internet are fine, only DNS lookups paused (try 1.1.1.1 or 9.9.9.9 DNS)."
            }
            (Lang::En, OutageCause::TargetStall) => {
                "Router/WAN/DNS looked normal, only web TCP stalled (~1000ms = likely lost SYN packet)."
            }

            (Lang::Tr, OutageCause::LinkDown) => {
                "Wi-Fi veya Ethernet bağlantısı bu bilgisayardan fiziksel olarak koptu (kablo/sürücü)."
            }
            (Lang::Tr, OutageCause::GatewayUnreachable) => {
                "Modem/router'a ulaşılamıyor — Wi-Fi, kablo veya router'ı kontrol edin."
            }
            (Lang::Tr, OutageCause::WanOutage) => {
                "Router erişilebilir ama dış internet (1.1.1.1 & 8.8.8.8) yok (ISS/modem sorunu)."
            }
            (Lang::Tr, OutageCause::DnsFailure) => {
                "IP bağlantısı var ama site isimleri çözümlenemiyor (DNS sunucusu sorunu)."
            }
            (Lang::Tr, OutageCause::TargetUnreachable) => {
                "İnternet ve DNS açık, yalnızca HTTPS test adresine bağlanılamadı."
            }
            (Lang::Tr, OutageCause::LocalStall) => {
                "Router gecikmesi de fırladı — Wi-Fi güç tasarrufu, tarama veya router yükünü kontrol edin."
            }
            (Lang::Tr, OutageCause::WanStall) => {
                "Router normal ama dış internette paket kaybı/gecikme var (ISS veya modem yoğunluğu)."
            }
            (Lang::Tr, OutageCause::DnsStall) => {
                "Router ve internet normal, yalnızca DNS yanıtı takıldı (1.1.1.1 veya 9.9.9.9 denenebilir)."
            }
            (Lang::Tr, OutageCause::TargetStall) => {
                "Router/WAN/DNS normal, yalnızca web TCP bağlantısı takıldı (~1000ms = olası SYN kaybı)."
            }
        }
    }

    pub fn severity_tag(&self, sev: LogSeverity) -> &'static str {
        match (self.lang, sev) {
            (Lang::En, LogSeverity::Info) => "INFO   ",
            (Lang::En, LogSeverity::Warn) => "WARN   ",
            (Lang::En, LogSeverity::Error) => "DROP   ",
            (Lang::En, LogSeverity::Recovery) => "FIXED  ",
            (Lang::Tr, LogSeverity::Info) => "BİLGİ  ",
            (Lang::Tr, LogSeverity::Warn) => "UYARI  ",
            (Lang::Tr, LogSeverity::Error) => "KOPMA  ",
            (Lang::Tr, LogSeverity::Recovery) => "DÜZELDİ",
        }
    }

    pub fn probe_gateway(&self) -> &'static str {
        match self.lang {
            Lang::En => "Router / GW",
            Lang::Tr => "Router / GW",
        }
    }

    pub fn probe_primary_wan(&self) -> &'static str {
        "Cloudflare"
    }

    pub fn probe_secondary_wan(&self) -> &'static str {
        "Google"
    }

    pub fn probe_dns(&self) -> &'static str {
        match self.lang {
            Lang::En => "DNS Lookup",
            Lang::Tr => "DNS Çözümleme",
        }
    }

    pub fn probe_web(&self) -> &'static str {
        match self.lang {
            Lang::En => "Web (HTTPS)",
            Lang::Tr => "Web (HTTPS)",
        }
    }

    pub fn tab_live(&self) -> &'static str {
        match self.lang {
            Lang::En => "1:Live",
            Lang::Tr => "1:Canlı",
        }
    }

    pub fn tab_report(&self) -> &'static str {
        match self.lang {
            Lang::En => "2:Report",
            Lang::Tr => "2:Rapor",
        }
    }

    pub fn tab_logs(&self) -> &'static str {
        match self.lang {
            Lang::En => "3:Logs",
            Lang::Tr => "3:Günlük",
        }
    }

    pub fn tab_dns(&self) -> &'static str {
        "4:DNS"
    }

    pub fn paused_badge(&self) -> &'static str {
        match self.lang {
            Lang::En => "PAUSED",
            Lang::Tr => "DURAKLATILDI",
        }
    }

    pub fn detecting(&self) -> &'static str {
        match self.lang {
            Lang::En => "detecting...",
            Lang::Tr => "algılanıyor...",
        }
    }

    pub fn header_uptime(&self) -> &'static str {
        "Uptime "
    }

    pub fn header_drops(&self) -> &'static str {
        match self.lang {
            Lang::En => "Drops ",
            Lang::Tr => "Kopma ",
        }
    }

    pub fn header_stalls(&self) -> &'static str {
        match self.lang {
            Lang::En => " Stalls ",
            Lang::Tr => " Takılma ",
        }
    }

    pub fn health_panel_title(&self) -> &'static str {
        match self.lang {
            Lang::En => " Network Health & Plain-English Summary ",
            Lang::Tr => " Ağ Sağlığı ve Basit Özet ",
        }
    }

    pub fn health_score_label(&self) -> &'static str {
        match self.lang {
            Lang::En => "Health",
            Lang::Tr => "Sağlık",
        }
    }

    pub fn wifi_signal_quality(&self, dbm: i32) -> &'static str {
        match self.lang {
            Lang::En => {
                if dbm >= -55 {
                    "Excellent"
                } else if dbm >= -67 {
                    "Good"
                } else if dbm >= -75 {
                    "Fair"
                } else {
                    "Weak"
                }
            }
            Lang::Tr => {
                if dbm >= -55 {
                    "Mükemmel"
                } else if dbm >= -67 {
                    "İyi"
                } else if dbm >= -75 {
                    "Orta"
                } else {
                    "Zayıf"
                }
            }
        }
    }

    pub fn card_measuring(&self) -> &'static str {
        match self.lang {
            Lang::En => "measuring...",
            Lang::Tr => "ölçülüyor...",
        }
    }

    pub fn card_down(&self) -> &'static str {
        match self.lang {
            Lang::En => "DOWN",
            Lang::Tr => "KOPTU",
        }
    }

    pub fn card_avg(&self) -> &'static str {
        match self.lang {
            Lang::En => "avg ",
            Lang::Tr => "ort ",
        }
    }

    pub fn card_jitter(&self) -> &'static str {
        match self.lang {
            Lang::En => "  jtr ",
            Lang::Tr => "  jtr ",
        }
    }

    pub fn card_loss(&self) -> &'static str {
        match self.lang {
            Lang::En => "loss ",
            Lang::Tr => "kayıp ",
        }
    }

    pub fn chart_title(&self, target: &str, resolved_ip: Option<&str>) -> String {
        let ip_part = resolved_ip.map(|ip| format!(" [{ip}]")).unwrap_or_default();
        match self.lang {
            Lang::En => format!(" Live Latency (ms) — Web Test: {target}{ip_part} "),
            Lang::Tr => format!(" Canlı Gecikme Grafiği (ms) — Web Testi: {target}{ip_part} "),
        }
    }

    pub fn now_label(&self) -> &'static str {
        match self.lang {
            Lang::En => "now",
            Lang::Tr => "şimdi",
        }
    }

    pub fn timeline_prefix(&self) -> &'static str {
        match self.lang {
            Lang::En => " Connection Timeline (",
            Lang::Tr => " Bağlantı Zaman Çizelgesi (",
        }
    }

    pub fn timeline_online(&self) -> &'static str {
        match self.lang {
            Lang::En => " Online  ",
            Lang::Tr => " Çevrimiçi  ",
        }
    }

    pub fn timeline_stall(&self) -> &'static str {
        match self.lang {
            Lang::En => " Stall/Slow  ",
            Lang::Tr => " Takılma/Yavaş  ",
        }
    }

    pub fn timeline_drop(&self) -> &'static str {
        match self.lang {
            Lang::En => " Drop) ",
            Lang::Tr => " Kopma) ",
        }
    }

    pub fn recent_incidents_title(&self) -> &'static str {
        match self.lang {
            Lang::En => " Recent Drops & Stalls ",
            Lang::Tr => " Son Kopmalar ve Takılmalar ",
        }
    }

    pub fn all_incidents_title(&self) -> &'static str {
        match self.lang {
            Lang::En => " All Recorded Drops & Stalls ",
            Lang::Tr => " Tüm Kopma ve Takılma Kayıtları ",
        }
    }

    pub fn no_incidents_msg(&self, stall_ms: f64) -> String {
        match self.lang {
            Lang::En => format!(
                "No drops or stutters (>={stall_ms:.0}ms) detected yet — your network looks stable."
            ),
            Lang::Tr => format!(
                "Henüz kopma veya takılma (>={stall_ms:.0}ms) tespit edilmedi — ağınız stabil görünüyor."
            ),
        }
    }

    pub fn table_headers(&self) -> [&'static str; 7] {
        match self.lang {
            Lang::En => [
                "#",
                "Type",
                "Start",
                "End",
                "Duration",
                "Likely Cause",
                "Layer Snapshot & Details",
            ],
            Lang::Tr => [
                "#",
                "Tür",
                "Başlangıç",
                "Bitiş",
                "Süre",
                "Olası Neden",
                "Anlık Katman Ölçümü & Detay",
            ],
        }
    }

    pub fn ongoing_label(&self) -> &'static str {
        match self.lang {
            Lang::En => "ONGOING",
            Lang::Tr => "DEVAM EDİYOR",
        }
    }

    pub fn report_cause_title(&self) -> &'static str {
        match self.lang {
            Lang::En => " Root Cause Breakdown ",
            Lang::Tr => " Kopma ve Takılma Nedenleri ",
        }
    }

    pub fn report_diag_title(&self) -> &'static str {
        match self.lang {
            Lang::En => " Network Hardware & Linux Diagnostics ",
            Lang::Tr => " Ağ Donanımı ve CachyOS Tanısı ",
        }
    }

    pub fn report_hard_drops(&self) -> &'static str {
        match self.lang {
            Lang::En => "Full Drops: ",
            Lang::Tr => "Tam Kopma: ",
        }
    }

    pub fn report_stalls(&self) -> &'static str {
        match self.lang {
            Lang::En => "   Stalls: ",
            Lang::Tr => "   Takılma: ",
        }
    }

    pub fn report_total_impact(&self) -> &'static str {
        match self.lang {
            Lang::En => "   Total Impact: ",
            Lang::Tr => "   Toplam Etki: ",
        }
    }

    pub fn report_no_incidents(&self) -> &'static str {
        match self.lang {
            Lang::En => "No drops or stalls recorded in this session.",
            Lang::Tr => "Bu oturumda henüz kopma veya takılma kaydedilmedi.",
        }
    }

    pub fn diag_iface(&self) -> &'static str {
        match self.lang {
            Lang::En => "Interface: ",
            Lang::Tr => "Arayüz: ",
        }
    }

    pub fn diag_driver(&self) -> &'static str {
        match self.lang {
            Lang::En => "  Driver: ",
            Lang::Tr => "  Sürücü: ",
        }
    }

    pub fn diag_state(&self) -> &'static str {
        match self.lang {
            Lang::En => "  State: ",
            Lang::Tr => "  Durum: ",
        }
    }

    pub fn diag_link_flaps(&self) -> &'static str {
        match self.lang {
            Lang::En => "Link Flaps (carrier_changes): ",
            Lang::Tr => "Link Dalgalanması (carrier_changes): ",
        }
    }

    pub fn diag_total(&self) -> &'static str {
        match self.lang {
            Lang::En => "total",
            Lang::Tr => "toplam",
        }
    }

    pub fn diag_nic_drops(&self) -> &'static str {
        match self.lang {
            Lang::En => "NIC Packet Drops/Errors: ",
            Lang::Tr => "Ağ Kartı Paket Kaybı/Hata: ",
        }
    }

    pub fn diag_power_save(&self) -> &'static str {
        match self.lang {
            Lang::En => "Wi-Fi Power Save: ",
            Lang::Tr => "Wi-Fi Güç Tasarrufu: ",
        }
    }

    pub fn diag_power_save_on_warn(&self) -> &'static str {
        match self.lang {
            Lang::En => "ON (may cause brief stalls!)",
            Lang::Tr => "AÇIK (anlık takılmalara yol açabilir!)",
        }
    }

    pub fn diag_power_save_off(&self) -> &'static str {
        match self.lang {
            Lang::En => "OFF (recommended)",
            Lang::Tr => "KAPALI (önerilen)",
        }
    }

    pub fn diag_log_file(&self) -> &'static str {
        match self.lang {
            Lang::En => "Event Log: ",
            Lang::Tr => "Olay Logu: ",
        }
    }

    pub fn diag_export_tip(&self) -> &'static str {
        match self.lang {
            Lang::En => "Tip: Press [e] to export a full Markdown report, or [l] to switch EN/TR.",
            Lang::Tr => "İpucu: [e] ile tam Markdown raporu alabilir, [l] ile EN/TR dil değiştirebilirsiniz.",
        }
    }

    pub fn logs_title(&self, count: usize) -> String {
        match self.lang {
            Lang::En => format!(" Live Event Log ({count} entries) "),
            Lang::Tr => format!(" Canlı Olay Günlüğü ({count} kayıt) "),
        }
    }

    pub fn footer_help(&self, notify_enabled: bool, is_dns_tab: bool) -> Vec<(&'static str, &'static str, bool)> {
        if is_dns_tab {
            return match self.lang {
                Lang::En => vec![
                    (" [Tab/1-4]", " View  ", false),
                    ("[↑/↓]", " Select  ", false),
                    ("[Enter]", " Apply DNS  ", true),
                    ("[r]", " Benchmark  ", false),
                    ("[s]", " Sort  ", false),
                    ("[c]", " Reset  ", false),
                    ("[l]", " Lang:EN  ", true),
                    ("[q]", " Quit", false),
                ],
                Lang::Tr => vec![
                    (" [Tab/1-4]", " Görünüm  ", false),
                    ("[↑/↓]", " Seç  ", false),
                    ("[Enter]", " DNS Uygula  ", true),
                    ("[r]", " Hız Testi  ", false),
                    ("[s]", " Sırala  ", false),
                    ("[c]", " Sıfırla  ", false),
                    ("[l]", " Dil:TR  ", true),
                    ("[q]", " Çıkış", false),
                ],
            };
        }
        match self.lang {
            Lang::En => vec![
                (" [Tab/1-4]", " View  ", false),
                ("[↑/↓]", " Scroll  ", false),
                ("[p]", " Pause  ", false),
                ("[e]", " Export  ", false),
                ("[n]", if notify_enabled { " Notify:ON  " } else { " Notify:OFF  " }, notify_enabled),
                ("[l]", " Lang:EN  ", true),
                ("[r]", " Reset  ", false),
                ("[q]", " Quit", false),
            ],
            Lang::Tr => vec![
                (" [Tab/1-4]", " Görünüm  ", false),
                ("[↑/↓]", " Kaydır  ", false),
                ("[p]", " Duraklat  ", false),
                ("[e]", " Rapor Al  ", false),
                ("[n]", if notify_enabled { " Bildirim:AÇIK  " } else { " Bildirim:KAPALI  " }, notify_enabled),
                ("[l]", " Dil:TR  ", true),
                ("[r]", " Sıfırla  ", false),
                ("[q]", " Çıkış", false),
            ],
        }
    }

    pub fn dns_summary_title(&self) -> &'static str {
        match self.lang {
            Lang::En => " Active DNS & Speed Benchmark ",
            Lang::Tr => " Aktif DNS ve Hız Karşılaştırması ",
        }
    }

    pub fn dns_table_title(&self, sorted: bool, benchmarking: bool) -> String {
        match self.lang {
            Lang::En => {
                let mut parts = vec![" DNS Providers (Select & Press Enter to Activate)"];
                if benchmarking {
                    parts.push(" — testing...");
                } else if sorted {
                    parts.push(" — sorted by fastest");
                }
                format!("{} ", parts.concat())
            }
            Lang::Tr => {
                let mut parts = vec![" DNS Sunucuları (Seçip Enter ile Aktif Et)"];
                if benchmarking {
                    parts.push(" — ölçülüyor...");
                } else if sorted {
                    parts.push(" — en hızlıya göre sıralı");
                }
                format!("{} ", parts.concat())
            }
        }
    }

    pub fn dns_conn_label(&self) -> &'static str {
        match self.lang {
            Lang::En => "Connection: ",
            Lang::Tr => "Bağlantı: ",
        }
    }

    pub fn dns_active_label(&self) -> &'static str {
        match self.lang {
            Lang::En => "Active DNS: ",
            Lang::Tr => "Aktif DNS: ",
        }
    }

    pub fn dns_fastest_label(&self) -> &'static str {
        match self.lang {
            Lang::En => "Fastest: ",
            Lang::Tr => "En Hızlı: ",
        }
    }

    pub fn dns_hint_line(&self) -> &'static str {
        match self.lang {
            Lang::En => "Select any DNS server and press [Enter] to apply via NetworkManager immediately. Press [r] to re-test latency or [s] to sort by speed.",
            Lang::Tr => "İstediğiniz DNS sunucusunu seçip [Enter] ile NetworkManager üzerinden anında aktif edebilirsiniz. [r] ile hız testini yenileyin, [s] ile hıza göre sıralayın.",
        }
    }

    pub fn dns_headers(&self) -> [&'static str; 7] {
        match self.lang {
            Lang::En => [
                "State",
                "Provider",
                "DNS Servers",
                "Avg",
                "Speed",
                "Min",
                "Loss",
            ],
            Lang::Tr => [
                "Durum",
                "Sağlayıcı",
                "DNS Adresleri",
                "Ort",
                "Hız",
                "Min",
                "Kayıp",
            ],
        }
    }

    pub fn dns_badge_active(&self) -> &'static str {
        match self.lang {
            Lang::En => "● ACTIVE",
            Lang::Tr => "● AKTİF",
        }
    }

    pub fn dns_badge_fastest(&self) -> &'static str {
        match self.lang {
            Lang::En => "★ FAST",
            Lang::Tr => "★ HIZLI",
        }
    }

    pub fn dns_testing(&self) -> &'static str {
        match self.lang {
            Lang::En => "testing...",
            Lang::Tr => "ölçülüyor...",
        }
    }

    pub fn dns_timeout(&self) -> &'static str {
        match self.lang {
            Lang::En => "TIMEOUT",
            Lang::Tr => "ZAMAN AŞIMI",
        }
    }

    pub fn dns_applying_toast(&self, name: &str) -> String {
        match self.lang {
            Lang::En => format!("Applying DNS: {name}..."),
            Lang::Tr => format!("DNS uygulanıyor: {name}..."),
        }
    }

    pub fn dns_applied_toast(&self, desc: &str) -> String {
        match self.lang {
            Lang::En => format!("DNS activated: {desc}"),
            Lang::Tr => format!("DNS aktif edildi: {desc}"),
        }
    }

    pub fn dns_apply_failed_toast(&self, err: &str) -> String {
        match self.lang {
            Lang::En => format!("Failed to apply DNS: {err}"),
            Lang::Tr => format!("DNS uygulanamadı: {err}"),
        }
    }

    pub fn dns_bench_started_toast(&self) -> &'static str {
        match self.lang {
            Lang::En => "Benchmarking all DNS servers (UDP:53)...",
            Lang::Tr => "Tüm DNS sunucularının gecikmeleri ölçülüyor (UDP:53)...",
        }
    }

    pub fn custom_dns_title(&self) -> &'static str {
        match self.lang {
            Lang::En => " Custom DNS Servers ",
            Lang::Tr => " Özel DNS Adresleri ",
        }
    }

    pub fn custom_dns_prompt(&self) -> &'static str {
        match self.lang {
            Lang::En => "Enter 1 to 3 IPv4 DNS addresses separated by comma or space (e.g. 1.1.1.1, 9.9.9.9):",
            Lang::Tr => "Virgül veya boşlukla ayırarak 1-3 adet IPv4 DNS adresi girin (örn. 1.1.1.1, 9.9.9.9):",
        }
    }

    pub fn custom_dns_footer(&self) -> &'static str {
        match self.lang {
            Lang::En => "[Enter] Apply   [Esc] Cancel",
            Lang::Tr => "[Enter] Uygula   [Esc] İptal",
        }
    }

    pub fn toast_paused(&self, paused: bool) -> &'static str {
        match (self.lang, paused) {
            (Lang::En, true) => "Monitoring paused",
            (Lang::En, false) => "Monitoring resumed",
            (Lang::Tr, true) => "İzleme duraklatıldı",
            (Lang::Tr, false) => "İzleme devam ediyor",
        }
    }

    pub fn toast_notify(&self, enabled: bool) -> &'static str {
        match (self.lang, enabled) {
            (Lang::En, true) => "Desktop notifications (notify-send) enabled",
            (Lang::En, false) => "Desktop notifications disabled",
            (Lang::Tr, true) => "Masaüstü bildirimleri (notify-send) açıldı",
            (Lang::Tr, false) => "Masaüstü bildirimleri kapatıldı",
        }
    }

    pub fn toast_reset(&self) -> &'static str {
        match self.lang {
            Lang::En => "Session reset — stats, charts, logs, and DNS tests cleared",
            Lang::Tr => "Oturum sıfırlandı — istatistik, grafik, günlük ve DNS testleri temizlendi",
        }
    }

    pub fn toast_lang_switched(&self) -> &'static str {
        match self.lang {
            Lang::En => "Language switched to English",
            Lang::Tr => "Dil Türkçe olarak değiştirildi",
        }
    }

    pub fn toast_report_saved(&self, path: &str) -> String {
        match self.lang {
            Lang::En => format!("Report exported: {path}"),
            Lang::Tr => format!("Rapor kaydedildi: {path}"),
        }
    }

    pub fn toast_report_err(&self, err: &str) -> String {
        match self.lang {
            Lang::En => format!("Export error: {err}"),
            Lang::Tr => format!("Rapor hatası: {err}"),
        }
    }

    pub fn format_duration(&self, secs: f64) -> String {
        match self.lang {
            Lang::En => {
                if secs < 60.0 {
                    format!("{secs:.1}s")
                } else if secs < 3600.0 {
                    let m = (secs / 60.0).floor() as u64;
                    let s = (secs % 60.0).floor() as u64;
                    format!("{m}m {s:02}s")
                } else {
                    let h = (secs / 3600.0).floor() as u64;
                    let m = ((secs % 3600.0) / 60.0).floor() as u64;
                    let s = (secs % 60.0).floor() as u64;
                    format!("{h}h {m:02}m {s:02}s")
                }
            }
            Lang::Tr => {
                if secs < 60.0 {
                    format!("{secs:.1}sn")
                } else if secs < 3600.0 {
                    let m = (secs / 60.0).floor() as u64;
                    let s = (secs % 60.0).floor() as u64;
                    format!("{m}dk {s:02}sn")
                } else {
                    let h = (secs / 3600.0).floor() as u64;
                    let m = ((secs % 3600.0) / 60.0).floor() as u64;
                    let s = (secs % 60.0).floor() as u64;
                    format!("{h}sa {m:02}dk {s:02}sn")
                }
            }
        }
    }
}
