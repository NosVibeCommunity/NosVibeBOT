#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nosvibebot_plugin_api::{Call, Host, Plugin, Result, Value, async_trait, bail};
use serde::{Deserialize, Serialize};

const MAX_RECENT_ALERTS: usize = 8;

pub fn plugin() -> impl Plugin {
    EventTimersPlugin { state: Arc::new(Mutex::new(SharedState::default())) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum EventCategory {
    Combat,
    Raid,
    Pvp,
    Leveling,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Config {
    #[serde(default = "default_server")]
    server: String,
    /// `"auto"` uses the browser/OS local time in UI; `"server"` uses CET/CEST;
    /// `"utc+3"`, `"utc-5"`, etc. uses a fixed UTC offset in minutes.
    #[serde(default = "default_tz_mode")]
    timezone_mode: String,
    #[serde(default)]
    timezone_offset_minutes: i32,
    #[serde(default = "default_true")]
    desktop_toast: bool,
    #[serde(default = "default_true")]
    sound_enabled: bool,
    #[serde(default = "default_true")]
    remind_15m: bool,
    #[serde(default = "default_true")]
    remind_5m: bool,
    #[serde(default)]
    remind_1m: bool,
    #[serde(default)]
    remind_start: bool,
    #[serde(default)]
    hourly_ic_event: bool,
    #[serde(default = "default_event_alerts")]
    event_alerts: HashMap<String, bool>,
}

fn default_server() -> String {
    "EU-Dragonveil".into()
}
fn default_tz_mode() -> String {
    "auto".into()
}
fn default_true() -> bool {
    true
}

fn default_event_alerts() -> HashMap<String, bool> {
    [
        ("instant-combat", true),
        ("asgobas-ic", true),
        ("rainbow-battle", false),
        ("sheep-raid", false),
        ("dodge-meteor", false),
        ("bushi-king", false),
        ("land-of-death", false),
        ("land-of-life", false),
        ("arena-of-talents", false),
        ("arena-of-masters", false),
        ("combat-arena", false),
        ("caligor", true),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server: default_server(),
            timezone_mode: default_tz_mode(),
            timezone_offset_minutes: 60,
            desktop_toast: true,
            sound_enabled: true,
            remind_15m: true,
            remind_5m: true,
            remind_1m: false,
            remind_start: false,
            hourly_ic_event: false,
            event_alerts: default_event_alerts(),
        }
    }
}

impl Config {
    fn alert_enabled(&self, event_id: &str) -> bool {
        self.event_alerts.get(event_id).copied().unwrap_or(false)
    }

    fn active_lead_minutes(&self) -> Vec<u32> {
        let mut leads = Vec::new();
        if self.remind_15m {
            leads.push(15);
        }
        if self.remind_5m {
            leads.push(5);
        }
        if self.remind_1m {
            leads.push(1);
        }
        if self.remind_start {
            leads.push(0);
        }
        leads
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AlertEntry {
    id: u64,
    event_id: String,
    event_name: String,
    lead_minutes: u32,
    channels: String,
    title: String,
    body: String,
    fired_at_unix: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct EventStatusView {
    id: String,
    name: String,
    category: EventCategory,
    note: String,
    alert_enabled: bool,
    active: bool,
    active_channels: Option<String>,
    ends_at_unix: Option<i64>,
    ends_in_secs: Option<i64>,
    next_start_unix: i64,
    starts_in_secs: i64,
    next_server_time: String,
    next_channels: String,
    weekend_only: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OverviewSnapshot {
    now_unix: i64,
    server_time_text: String,
    server_tz_label: String,
    server_offset_minutes: i32,
    config: Config,
    events: Vec<EventStatusView>,
    recent_alerts: Vec<AlertEntry>,
    last_alert_id: u64,
}

#[derive(Default)]
struct SharedState {
    loaded: bool,
    config: Config,
    fired_keys: HashSet<(String, i64, u32)>,
    recent_alerts: VecDeque<AlertEntry>,
    next_alert_id: u64,
}

struct EventSlot {
    hour: u8,
    minute: u8,
    duration_mins: u32,
    channels: &'static str,
    /// Bitmask for weekdays: bit 0 = Mon .. bit 6 = Sun. `0x7F` = every day, `0x60` = Sat+Sun.
    days_mask: u8,
}

struct EventSpec {
    id: &'static str,
    name: &'static str,
    category: EventCategory,
    note: &'static str,
    weekend_only: bool,
    slots: Vec<EventSlot>,
}

const EVERY_DAY: u8 = 0b0111_1111;
const WEEKEND: u8 = (1 << 5) | (1 << 6);

fn event_catalog(hourly_ic_event: bool) -> Vec<EventSpec> {
    let all_hours = |duration_mins, channels| -> Vec<EventSlot> {
        (0..24u8)
            .map(|hour| EventSlot {
                hour,
                minute: 0,
                duration_mins,
                channels,
                days_mask: EVERY_DAY,
            })
            .collect()
    };

    let even_hours = |duration_mins, channels| -> Vec<EventSlot> {
        (0..24u8).step_by(2).map(|hour| EventSlot { hour, minute: 0, duration_mins, channels, days_mask: EVERY_DAY }).collect()
    };

    let odd_hours = |duration_mins, channels| -> Vec<EventSlot> {
        (1..24u8).step_by(2).map(|hour| EventSlot { hour, minute: 0, duration_mins, channels, days_mask: EVERY_DAY }).collect()
    };

    let every_3h_at_15 = |start_hour: u8, channels: &'static str| -> Vec<EventSlot> {
        (start_hour..24u8)
            .step_by(3)
            .map(|hour| EventSlot { hour, minute: 15, duration_mins: 15, channels, days_mask: EVERY_DAY })
            .collect()
    };

    vec![
        EventSpec {
            id: "instant-combat",
            name: "Instant Combat",
            category: EventCategory::Combat,
            note: if hourly_ic_event {
                "Every hour (00:00 – 23:00 · Event active)"
            } else {
                "Every even hour (00:00 – 22:00)"
            },
            weekend_only: false,
            slots: if hourly_ic_event {
                all_hours(15, "CH 1–3")
            } else {
                even_hours(15, "CH 1–3")
            },
        },
        EventSpec {
            id: "asgobas-ic",
            name: "Asgobas' Instant Combat",
            category: EventCategory::Combat,
            note: "Hero Lv. 10+ · 11:30, 17:30, 21:30, 23:30",
            weekend_only: false,
            slots: [11u8, 17, 21, 23]
                .into_iter()
                .map(|hour| EventSlot { hour, minute: 30, duration_mins: 15, channels: "CH 1–3", days_mask: EVERY_DAY })
                .collect(),
        },
        EventSpec {
            id: "rainbow-battle",
            name: "Rainbow Battle",
            category: EventCategory::Pvp,
            note: "Every odd hour (01:00 – 23:00)",
            weekend_only: false,
            slots: odd_hours(10, "CH 1–7"),
        },
        EventSpec {
            id: "sheep-raid",
            name: "Sheep Farm Raid",
            category: EventCategory::Raid,
            note: "Every 3 hours at :15 (01:15, 04:15, ...)",
            weekend_only: false,
            slots: every_3h_at_15(1, "CH 1–2"),
        },
        EventSpec {
            id: "dodge-meteor",
            name: "Dodge Meteor Raid",
            category: EventCategory::Raid,
            note: "Every 3 hours at :15 (02:15, 05:15, ...)",
            weekend_only: false,
            slots: every_3h_at_15(2, "CH 1–2"),
        },
        EventSpec {
            id: "bushi-king",
            name: "Bushi King Defence Raid",
            category: EventCategory::Raid,
            note: "Every 3 hours at :15 (00:15, 03:15, ...)",
            weekend_only: false,
            slots: every_3h_at_15(0, "CH 1–2"),
        },
        EventSpec {
            id: "land-of-death",
            name: "Land of Death",
            category: EventCategory::Leveling,
            note: "2h window · Dark Horn appears after 1h",
            weekend_only: false,
            slots: vec![
                EventSlot { hour: 0, minute: 0, duration_mins: 120, channels: "CH 7", days_mask: EVERY_DAY },
                EventSlot { hour: 3, minute: 0, duration_mins: 120, channels: "CH 1", days_mask: EVERY_DAY },
                EventSlot { hour: 6, minute: 0, duration_mins: 120, channels: "CH 1", days_mask: EVERY_DAY },
                EventSlot { hour: 9, minute: 0, duration_mins: 120, channels: "CH 2", days_mask: EVERY_DAY },
                EventSlot { hour: 12, minute: 0, duration_mins: 120, channels: "CH 3", days_mask: EVERY_DAY },
                EventSlot { hour: 15, minute: 0, duration_mins: 120, channels: "CH 2, 3, 6", days_mask: EVERY_DAY },
                EventSlot { hour: 18, minute: 0, duration_mins: 120, channels: "CH 4, 5, 7", days_mask: EVERY_DAY },
                EventSlot { hour: 21, minute: 0, duration_mins: 120, channels: "CH 4, 5, 6", days_mask: EVERY_DAY },
            ],
        },
        EventSpec {
            id: "land-of-life",
            name: "Land of Life",
            category: EventCategory::Leveling,
            note: "2h cycle · Asgobas spawns every odd hour",
            weekend_only: false,
            slots: even_hours(120, "CH 1–7"),
        },
        EventSpec {
            id: "arena-of-talents",
            name: "Arena of Talents",
            category: EventCategory::Pvp,
            note: "Daily 13:00 – 22:00 server time",
            weekend_only: false,
            slots: vec![EventSlot { hour: 13, minute: 0, duration_mins: 540, channels: "CH 3–5", days_mask: EVERY_DAY }],
        },
        EventSpec {
            id: "arena-of-masters",
            name: "Arena of Masters",
            category: EventCategory::Pvp,
            note: "Saturday & Sunday · 15:00 – 22:00",
            weekend_only: true,
            slots: vec![EventSlot { hour: 15, minute: 0, duration_mins: 420, channels: "CH 5", days_mask: WEEKEND }],
        },
        EventSpec {
            id: "combat-arena",
            name: "Combat Arena",
            category: EventCategory::Pvp,
            note: "Daily · 19:00 & 22:00 (Act 4)",
            weekend_only: false,
            slots: vec![
                EventSlot { hour: 19, minute: 0, duration_mins: 30, channels: "CH 51", days_mask: EVERY_DAY },
                EventSlot { hour: 22, minute: 0, duration_mins: 30, channels: "CH 51", days_mask: EVERY_DAY },
            ],
        },
        EventSpec {
            id: "caligor",
            name: "Caligor Raid",
            category: EventCategory::Raid,
            note: "Saturday & Sunday · 17:00 & 20:00 (Act 4)",
            weekend_only: true,
            slots: vec![
                EventSlot { hour: 17, minute: 0, duration_mins: 60, channels: "CH 51", days_mask: WEEKEND },
                EventSlot { hour: 20, minute: 0, duration_mins: 60, channels: "CH 51", days_mask: WEEKEND },
            ],
        },
    ]
}

// ---- Pure-Rust civil calendar & Europe/Berlin (CET/CEST) math ----

fn now_unix_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Howard Hinnant's civil-to-days algorithm (1970-01-01 = 0).
fn days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Howard Hinnant's days-to-civil algorithm (0 = 1970-01-01).
fn civil_from_days(days: i64) -> (i32, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = (y + i64::from(m <= 2)) as i32;
    (year, m as u8, d as u8)
}

/// Weekday from Unix days: 0 = Monday .. 6 = Sunday.
fn weekday_from_days(days: i64) -> u8 {
    (days + 3).rem_euclid(7) as u8
}

/// Last Sunday of a 31-day month (March or October).
fn last_sunday_of_31_day_month(year: i32, month: u8) -> u8 {
    let wd = weekday_from_days(days_from_civil(year, month, 31));
    let back = if wd == 6 { 0 } else { wd + 1 };
    31 - back
}

/// Offset in minutes for Europe/Berlin (NosTale official server time):
/// +120 (CEST) from last Sunday of March 01:00 UTC to last Sunday of October 01:00 UTC,
/// +60 (CET) otherwise.
fn berlin_offset_minutes(utc_secs: i64) -> i32 {
    let (year, _, _) = civil_from_days(utc_secs.div_euclid(86_400));
    let dst_start = days_from_civil(year, 3, last_sunday_of_31_day_month(year, 3)) * 86_400 + 3600;
    let dst_end = days_from_civil(year, 10, last_sunday_of_31_day_month(year, 10)) * 86_400 + 3600;
    if utc_secs >= dst_start && utc_secs < dst_end { 120 } else { 60 }
}

fn berlin_wall_to_utc(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> i64 {
    let wall = days_from_civil(year, month, day) * 86_400 + i64::from(hour) * 3600 + i64::from(minute) * 60;
    let cest_candidate = wall - 7200;
    if berlin_offset_minutes(cest_candidate) == 120 { cest_candidate } else { wall - 3600 }
}

fn format_hms(unix_secs: i64, offset_minutes: i32) -> String {
    let local = unix_secs + i64::from(offset_minutes) * 60;
    let tod = local.rem_euclid(86_400);
    let h = tod / 3600;
    let m = (tod % 3600) / 60;
    let s = tod % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

fn format_hm(unix_secs: i64, offset_minutes: i32) -> String {
    let local = unix_secs + i64::from(offset_minutes) * 60;
    let tod = local.rem_euclid(86_400);
    let h = tod / 3600;
    let m = (tod % 3600) / 60;
    format!("{h:02}:{m:02}")
}

fn evaluate_event(spec: &EventSpec, now_utc: i64, alert_enabled: bool) -> EventStatusView {
    let server_offset = berlin_offset_minutes(now_utc);
    let server_day = (now_utc + i64::from(server_offset) * 60).div_euclid(86_400);

    let mut active_match: Option<(i64, &'static str)> = None;
    let mut next_match: Option<(i64, u8, u8, &'static str)> = None;

    for day_delta in -1..=8i64 {
        let day_num = server_day + day_delta;
        let wd = weekday_from_days(day_num);
        let wd_bit = 1u8 << wd;
        let (y, m, d) = civil_from_days(day_num);

        for slot in &spec.slots {
            if slot.days_mask & wd_bit == 0 {
                continue;
            }
            let start_utc = berlin_wall_to_utc(y, m, d, slot.hour, slot.minute);
            let end_utc = start_utc + i64::from(slot.duration_mins) * 60;

            if start_utc <= now_utc && now_utc < end_utc {
                match active_match {
                    Some((prev_end, _)) if end_utc <= prev_end => {}
                    _ => active_match = Some((end_utc, slot.channels)),
                }
            }
            if start_utc > now_utc {
                match next_match {
                    Some((prev_start, _, _, _)) if start_utc >= prev_start => {}
                    _ => next_match = Some((start_utc, slot.hour, slot.minute, slot.channels)),
                }
            }
        }
    }

    let (next_start_unix, next_h, next_m, next_channels) = next_match.unwrap_or((now_utc, 0, 0, ""));

    EventStatusView {
        id: spec.id.into(),
        name: spec.name.into(),
        category: spec.category,
        note: spec.note.into(),
        alert_enabled,
        active: active_match.is_some(),
        active_channels: active_match.map(|(_, ch)| ch.to_string()),
        ends_at_unix: active_match.map(|(end, _)| end),
        ends_in_secs: active_match.map(|(end, _)| (end - now_utc).max(0)),
        next_start_unix,
        starts_in_secs: (next_start_unix - now_utc).max(0),
        next_server_time: format!("{next_h:02}:{next_m:02}"),
        next_channels: next_channels.into(),
        weekend_only: spec.weekend_only,
    }
}

// ---- Native Windows Toast notifications (no subprocesses, no unsafe) ----

#[cfg(all(windows, not(test)))]
fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(all(windows, not(test)))]
fn show_desktop_toast(title: &str, body: &str, with_sound: bool) -> std::result::Result<(), String> {
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    use windows::core::HSTRING;

    const APP_ID: &str = "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe";

    let audio = if with_sound { r#"<audio src="ms-winsoundevent:Notification.Reminder"/>"# } else { r#"<audio silent="true"/>"# };
    let xml = format!(
        r#"<toast duration="short"><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual>{audio}</toast>"#,
        escape_xml(title),
        escape_xml(body),
    );

    let doc = XmlDocument::new().map_err(|e| e.to_string())?;
    doc.LoadXml(&HSTRING::from(xml)).map_err(|e| e.to_string())?;
    let toast = ToastNotification::CreateToastNotification(&doc).map_err(|e| e.to_string())?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID)).map_err(|e| e.to_string())?;
    notifier.Show(&toast).map_err(|e| e.to_string())
}

#[cfg(any(not(windows), test))]
fn show_desktop_toast(_title: &str, _body: &str, _with_sound: bool) -> std::result::Result<(), String> {
    Ok(())
}

struct EventTimersPlugin {
    state: Arc<Mutex<SharedState>>,
}

impl EventTimersPlugin {
    fn ensure_loaded(&self, host: &Host) {
        let mut s = self.state.lock().unwrap();
        if s.loaded {
            return;
        }
        s.loaded = true;
        if let Ok(cfg) = host.settings::<Config>() {
            s.config = cfg;
        }
    }

    fn build_overview(&self, host: &Host, now_utc: i64) -> OverviewSnapshot {
        self.ensure_loaded(host);
        let (cfg, recent_alerts, last_alert_id) = {
            let s = self.state.lock().unwrap();
            (s.config.clone(), s.recent_alerts.iter().cloned().collect::<Vec<_>>(), s.next_alert_id)
        };

        let server_offset = berlin_offset_minutes(now_utc);
        let server_tz_label = if server_offset == 120 { "CEST" } else { "CET" };
        let catalog = event_catalog(cfg.hourly_ic_event);
        let mut events: Vec<EventStatusView> =
            catalog.iter().map(|spec| evaluate_event(spec, now_utc, cfg.alert_enabled(spec.id))).collect();

        events.sort_by(|a, b| b.active.cmp(&a.active).then(a.starts_in_secs.cmp(&b.starts_in_secs)).then(a.name.cmp(&b.name)));

        OverviewSnapshot {
            now_unix: now_utc,
            server_time_text: format_hms(now_utc, server_offset),
            server_tz_label: server_tz_label.into(),
            server_offset_minutes: server_offset,
            config: cfg,
            events,
            recent_alerts,
            last_alert_id,
        }
    }

    fn check_and_record_reminders(&self, host: &Host, now_utc: i64) -> Vec<(AlertEntry, bool, bool)> {
        self.ensure_loaded(host);
        let mut triggered = Vec::new();

        let mut s = self.state.lock().unwrap();
        let cfg = s.config.clone();
        let catalog = event_catalog(cfg.hourly_ic_event);
        let leads = cfg.active_lead_minutes();
        s.fired_keys.retain(|(_, start_unix, _)| *start_unix + 300 > now_utc);

        if leads.is_empty() {
            return triggered;
        }

        let server_offset = berlin_offset_minutes(now_utc);
        let tz_note = if cfg.timezone_mode == "custom" {
            let sign = if cfg.timezone_offset_minutes >= 0 { "+" } else { "-" };
            let abs = cfg.timezone_offset_minutes.abs();
            let h = abs / 60;
            let m = abs % 60;
            if m == 0 { format!("UTC{sign}{h}") } else { format!("UTC{sign}{h}:{m:02}") }
        } else {
            String::new()
        };

        for spec in &catalog {
            if !cfg.alert_enabled(spec.id) {
                continue;
            }
            let view = evaluate_event(spec, now_utc, true);
            for &lead_min in &leads {
                let lead_secs = i64::from(lead_min) * 60;
                // Trigger inside a 45-second window right at the threshold so starting the app
                // midway through the window does not fire stale earlier reminders.
                let hit = if lead_min == 0 {
                    view.active
                        && view.ends_at_unix.is_some()
                        && view.starts_in_secs > 0
                        && now_utc - (view.ends_at_unix.unwrap_or(now_utc) - i64::from(spec.slots[0].duration_mins) * 60) < 45
                } else {
                    view.starts_in_secs <= lead_secs && view.starts_in_secs > (lead_secs - 45).max(0)
                };
                if !hit {
                    continue;
                }

                let target_unix = if lead_min == 0 { view.ends_at_unix.unwrap_or(view.next_start_unix) } else { view.next_start_unix };
                let key = (spec.id.to_string(), target_unix, lead_min);
                if !s.fired_keys.insert(key) {
                    continue;
                }

                s.next_alert_id += 1;
                let channels = if lead_min == 0 {
                    view.active_channels.clone().unwrap_or_else(|| view.next_channels.clone())
                } else {
                    view.next_channels.clone()
                };
                let title =
                    if lead_min == 0 { format!("{} is starting now!", spec.name) } else { format!("{} in {lead_min} min", spec.name) };
                let time_part = if !tz_note.is_empty() {
                    format!(
                        "{} server / {} {tz_note}",
                        format_hm(view.next_start_unix, server_offset),
                        format_hm(view.next_start_unix, cfg.timezone_offset_minutes)
                    )
                } else {
                    format!("{} server", view.next_server_time)
                };
                let body = format!("{} · {} · {}", cfg.server, channels, time_part);
                let entry = AlertEntry {
                    id: s.next_alert_id,
                    event_id: spec.id.into(),
                    event_name: spec.name.into(),
                    lead_minutes: lead_min,
                    channels,
                    title,
                    body,
                    fired_at_unix: now_utc,
                };
                s.recent_alerts.push_front(entry.clone());
                while s.recent_alerts.len() > MAX_RECENT_ALERTS {
                    s.recent_alerts.pop_back();
                }
                triggered.push((entry, cfg.desktop_toast, cfg.sound_enabled));
            }
        }
        triggered
    }
}

#[async_trait]
impl Plugin for EventTimersPlugin {
    async fn run(&self, host: Host) -> Result<()> {
        self.ensure_loaded(&host);

        loop {
            let now_utc = now_unix_secs();
            let triggered = self.check_and_record_reminders(&host, now_utc);

            for (alert, desktop_toast, sound_enabled) in triggered {
                host.info(format!("{} — {}", alert.title, alert.body));
                if desktop_toast {
                    let title = alert.title.clone();
                    let body = alert.body.clone();
                    let res = tokio::task::spawn_blocking(move || show_desktop_toast(&title, &body, sound_enabled)).await;
                    if let Ok(Err(err)) = res {
                        host.warn(format!("desktop toast failed: {err}"));
                    }
                }
            }

            let _ = host.emit(self.build_overview(&host, now_utc));
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    async fn call(&self, call: Call) -> Result<Value> {
        self.ensure_loaded(&call.host);
        let now_utc = now_unix_secs();
        match call.method.as_str() {
            "overview" => Ok(serde_json::to_value(self.build_overview(&call.host, now_utc))?),
            "set_config" => {
                let cfg: Config = serde_json::from_value(call.params.get("config").cloned().unwrap_or_else(|| call.params.clone()))?;
                call.host.save_settings(&cfg)?;
                self.state.lock().unwrap().config = cfg;
                let snap = self.build_overview(&call.host, now_utc);
                let _ = call.host.emit(snap.clone());
                Ok(serde_json::to_value(snap)?)
            }
            "clear_alerts" => {
                self.state.lock().unwrap().recent_alerts.clear();
                let snap = self.build_overview(&call.host, now_utc);
                let _ = call.host.emit(snap.clone());
                Ok(serde_json::to_value(snap)?)
            }
            "test_notification" => {
                let (desktop_toast, sound_enabled, server) = {
                    let mut s = self.state.lock().unwrap();
                    s.next_alert_id += 1;
                    let entry = AlertEntry {
                        id: s.next_alert_id,
                        event_id: "test".into(),
                        event_name: "Test notification".into(),
                        lead_minutes: 5,
                        channels: "CH 1–3".into(),
                        title: "NosVibeBOT · Event reminder test".into(),
                        body: format!("{} · Notifications are working!", s.config.server),
                        fired_at_unix: now_utc,
                    };
                    s.recent_alerts.push_front(entry);
                    while s.recent_alerts.len() > MAX_RECENT_ALERTS {
                        s.recent_alerts.pop_back();
                    }
                    (s.config.desktop_toast, s.config.sound_enabled, s.config.server.clone())
                };
                if desktop_toast {
                    let body = format!("{server} · Notifications are working!");
                    let res =
                        tokio::task::spawn_blocking(move || show_desktop_toast("NosVibeBOT · Event reminder test", &body, sound_enabled))
                            .await;
                    if let Ok(Err(err)) = res {
                        bail!("Desktop toast failed: {err}");
                    }
                }
                let snap = self.build_overview(&call.host, now_utc);
                let _ = call.host.emit(snap.clone());
                Ok(serde_json::to_value(snap)?)
            }
            other => bail!("event-timers has no method `{other}`"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nosvibebot_plugin_api::testkit::FakeHost;

    #[test]
    fn berlin_dst_transitions_match_eu_rules() {
        // 2026-03-29 is the last Sunday of March: DST switches at 01:00 UTC.
        let before_spring = days_from_civil(2026, 3, 29) * 86_400 + 3599;
        let at_spring = days_from_civil(2026, 3, 29) * 86_400 + 3600;
        assert_eq!(berlin_offset_minutes(before_spring), 60);
        assert_eq!(berlin_offset_minutes(at_spring), 120);

        // 2026-10-25 is the last Sunday of October: DST ends at 01:00 UTC.
        let before_fall = days_from_civil(2026, 10, 25) * 86_400 + 3599;
        let at_fall = days_from_civil(2026, 10, 25) * 86_400 + 3600;
        assert_eq!(berlin_offset_minutes(before_fall), 120);
        assert_eq!(berlin_offset_minutes(at_fall), 60);
    }

    #[test]
    fn schedules_resolve_active_and_next_accurately() {
        // Friday 2026-12-18 15:50 CET (14:50 UTC)
        let friday_1550_cet = berlin_wall_to_utc(2026, 12, 18, 15, 50);
        let catalog = event_catalog(false);

        // Instant Combat: next is 16:00 CET (10 min away)
        let ic = catalog.iter().find(|e| e.id == "instant-combat").unwrap();
        let ic_view = evaluate_event(ic, friday_1550_cet, true);
        assert!(!ic_view.active);
        assert_eq!(ic_view.next_server_time, "16:00");
        assert_eq!(ic_view.starts_in_secs, 600);

        // Land of Death: active at 15:50 CET (15:00 - 17:00 on CH 2, 3, 6), next at 18:00 (CH 4, 5, 7)
        let lod = catalog.iter().find(|e| e.id == "land-of-death").unwrap();
        let lod_view = evaluate_event(lod, friday_1550_cet, false);
        assert!(lod_view.active);
        assert_eq!(lod_view.active_channels.as_deref(), Some("CH 2, 3, 6"));
        assert_eq!(lod_view.next_server_time, "18:00");
        assert_eq!(lod_view.next_channels, "CH 4, 5, 7");

        // Caligor (weekend only): on Friday 15:50 CET, next is Saturday 17:00 CET (25h10m away)
        let caligor = catalog.iter().find(|e| e.id == "caligor").unwrap();
        let cal_view = evaluate_event(caligor, friday_1550_cet, true);
        assert!(!cal_view.active);
        assert_eq!(cal_view.next_server_time, "17:00");
        assert_eq!(cal_view.starts_in_secs, 25 * 3600 + 10 * 60);

        let hourly_catalog = event_catalog(true);
        let ic_hourly = hourly_catalog.iter().find(|e| e.id == "instant-combat").unwrap();
        let friday_1450_cet = berlin_wall_to_utc(2026, 12, 18, 14, 50);
        let ic_hourly_view = evaluate_event(ic_hourly, friday_1450_cet, true);
        assert_eq!(ic_hourly_view.next_server_time, "15:00");
        assert_eq!(ic_hourly_view.starts_in_secs, 600);
    }

    #[tokio::test]
    async fn works_without_any_connected_game_client() {
        let fake = FakeHost::new();
        let host = fake.host();
        let plugin = EventTimersPlugin { state: Arc::new(Mutex::new(SharedState::default())) };

        let overview =
            plugin.call(Call { host: host.clone(), character: None, method: "overview".into(), params: Value::Null }).await.unwrap();
        assert_eq!(overview["events"].as_array().unwrap().len(), 12);

        let tested = plugin.call(Call { host, character: None, method: "test_notification".into(), params: Value::Null }).await.unwrap();
        assert_eq!(tested["recentAlerts"].as_array().unwrap().len(), 1);
    }
}
