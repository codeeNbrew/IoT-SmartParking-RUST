use chrono::{DateTime, Datelike, FixedOffset};

use crate::models::access_log::{AccessSource, GateStatus};
use crate::models::gate::Gate;
use crate::models::member::{DenyReason, EnrollRejection, MemberStatus};
use crate::models::timestamp;

const DISPLAY_DATE: &str = "%d-%m-%Y";

pub fn date(text: &str) -> String {
    timestamp::parse(text)
        .map(|time| time.format(DISPLAY_DATE).to_string())
        .unwrap_or_else(|| text.to_owned())
}

pub fn yes_no(value: bool) -> String {
    if value { "Ya" } else { "Tidak" }.to_owned()
}

pub fn gate_label(gate: &Gate) -> String {
    format!("{} ({})", gate.gate_name, gate.gate_sn)
}

pub fn source(source: AccessSource) -> &'static str {
    match source {
        AccessSource::Scan => "Kartu",
        AccessSource::Manual => "Manual",
    }
}

pub fn gate_status(status: Option<GateStatus>) -> &'static str {
    match status {
        None => "-",
        Some(GateStatus::Pending) => "Menunggu",
        Some(GateStatus::Opened) => "Terbuka",
        Some(GateStatus::Passed) => "Lewat",
        Some(GateStatus::Timeout) => "Timeout",
    }
}

pub fn deny_reason(reason: Option<DenyReason>) -> &'static str {
    match reason {
        None => "",
        Some(DenyReason::NotRegistered) => "Tidak terdaftar",
        Some(DenyReason::Inactive) => "Tidak aktif",
        Some(DenyReason::Expired) => "Kedaluwarsa",
        Some(DenyReason::AlreadyInside) => "Sudah di dalam",
        Some(DenyReason::NotInside) => "Tidak di dalam",
    }
}

pub fn enroll_rejection(rejection: EnrollRejection) -> &'static str {
    match rejection {
        EnrollRejection::AlreadyRegistered => "kartu sudah terdaftar",
        EnrollRejection::InvalidCard => "kartu tidak valid",
    }
}

const DAYS: [&str; 7] = [
    "Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu", "Minggu",
];
const MONTHS: [&str; 12] = [
    "Januari",
    "Februari",
    "Maret",
    "April",
    "Mei",
    "Juni",
    "Juli",
    "Agustus",
    "September",
    "Oktober",
    "November",
    "Desember",
];
const DASH: &str = "—";

pub fn clock_line(now: DateTime<FixedOffset>) -> String {
    let day = DAYS[now.weekday().num_days_from_monday() as usize];
    let month = MONTHS[now.month0() as usize];
    format!(
        "{day}, {} {month} {} · {} {}",
        now.day(),
        now.year(),
        now.format("%H:%M"),
        zone_label(*now.offset())
    )
}

fn zone_label(offset: FixedOffset) -> String {
    match offset.local_minus_utc() / 3600 {
        7 if offset.local_minus_utc() % 3600 == 0 => "WIB".to_owned(),
        8 if offset.local_minus_utc() % 3600 == 0 => "WITA".to_owned(),
        9 if offset.local_minus_utc() % 3600 == 0 => "WIT".to_owned(),
        _ => format!("UTC{offset}"),
    }
}

pub fn clock(text: &str) -> String {
    pattern(text, "%H:%M:%S")
}

pub fn hour_minute(text: &str) -> String {
    pattern(text, "%H:%M")
}

pub fn short_time(text: &str) -> String {
    pattern(text, "%d-%m %H:%M:%S")
}

pub fn log_time(text: &str, today: &str) -> String {
    if timestamp::date_part(text) == today {
        clock(text)
    } else {
        short_time(text)
    }
}

fn pattern(text: &str, pattern: &str) -> String {
    timestamp::parse(text)
        .map(|time| time.format(pattern).to_string())
        .unwrap_or_else(|| text.to_owned())
}

pub fn dash(value: Option<&str>) -> String {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DASH)
        .to_owned()
}

pub fn duration(minutes: Option<i64>) -> String {
    match minutes {
        None => DASH.to_owned(),
        Some(minutes) if minutes < 60 => format!("{minutes} m"),
        Some(minutes) => format!("{} j {} m", minutes / 60, minutes % 60),
    }
}

pub fn initials(name: &str) -> String {
    name.split_whitespace()
        .take(2)
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_uppercase)
        .collect()
}

pub fn member_status(status: MemberStatus) -> (&'static str, i32) {
    match status {
        MemberStatus::Active => ("Aktif", 1),
        MemberStatus::Inactive => ("Nonaktif", 0),
        MemberStatus::Pending => ("Belum berlaku", 3),
        MemberStatus::Expired => ("Kedaluwarsa", 2),
    }
}

pub fn device_gate_state(state: &str) -> (&'static str, &'static str, i32) {
    match state.trim().to_uppercase().as_str() {
        "IDLE" => ("Siaga", "siap menerima kartu", 0),
        "WAITING" => ("Menunggu", "menunggu keputusan aplikasi", 4),
        "OPEN" => ("Terbuka", "menunggu kendaraan lewat", 1),
        "VEHICLE" => ("Kendaraan lewat", "kendaraan di palang", 1),
        "CLOSING" => ("Menutup", "palang sedang menutup", 3),
        "ENROLL" => ("Mode daftar", "menunggu kartu baru", 4),
        _ => ("Tidak dikenal", "status perangkat tidak dikenal", 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_durations() {
        assert_eq!(duration(Some(42)), "42 m");
        assert_eq!(duration(Some(207)), "3 j 27 m");
        assert_eq!(duration(None), "—");
    }

    #[test]
    fn builds_initials() {
        assert_eq!(initials("budi santoso wijaya"), "BS");
        assert_eq!(initials("Siti"), "S");
    }

    #[test]
    fn formats_clock_line() {
        let now = timestamp::parse("2026-12-10T19:42:05+07:00").expect("valid time");
        assert_eq!(clock_line(now), "Kamis, 10 Desember 2026 · 19:42 WIB");
    }
}
