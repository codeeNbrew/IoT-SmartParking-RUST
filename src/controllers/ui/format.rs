use crate::models::access_log::{AccessResult, AccessSource, GateStatus};
use crate::models::gate::{Gate, GateType};
use crate::models::member::{DenyReason, EnrollRejection};
use crate::models::timestamp;

const DISPLAY_TIME: &str = "%d-%m-%Y %H:%M:%S";
const DISPLAY_DATE: &str = "%d-%m-%Y";

pub fn time(text: &str) -> String {
    timestamp::parse(text)
        .map(|time| time.format(DISPLAY_TIME).to_string())
        .unwrap_or_else(|| text.to_owned())
}

pub fn date(text: &str) -> String {
    timestamp::parse(text)
        .map(|time| time.format(DISPLAY_DATE).to_string())
        .unwrap_or_else(|| text.to_owned())
}

pub fn or_dash(value: Option<&str>) -> String {
    value.unwrap_or("-").to_owned()
}

pub fn yes_no(value: bool) -> String {
    if value { "Ya" } else { "Tidak" }.to_owned()
}

pub fn gate_label(gate: &Gate) -> String {
    format!("{} ({})", gate.gate_name, gate.gate_sn)
}

pub fn gate_type(gate_type: GateType) -> &'static str {
    match gate_type {
        GateType::In => "IN",
        GateType::Out => "OUT",
    }
}

pub fn source(source: AccessSource) -> &'static str {
    match source {
        AccessSource::Scan => "Kartu",
        AccessSource::Manual => "Manual",
    }
}

pub fn result(result: AccessResult) -> &'static str {
    match result {
        AccessResult::Granted => "Diizinkan",
        AccessResult::Denied => "Ditolak",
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
