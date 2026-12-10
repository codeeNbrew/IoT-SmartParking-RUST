use std::collections::BTreeMap;

use slint::ComponentHandle;

use crate::controllers::dashboard_controller::{self, DailyStats, Dashboard};
use crate::controllers::gate_controller::{self, DeviceStatus};
use crate::models::access_log::{AccessResult, GateActivity, GateStatus, LogEntry, ScanDetail};
use crate::models::gate::{Gate, GateType};
use crate::models::timestamp;
use crate::{AppState, DeviceRow, GateCard, LogRow, MainWindow, MonitorState, ScanCard, StatItem};

use super::{PAGE_MEMBER, Ui, format, member, model};

const TONE_NEUTRAL: i32 = 0;
const TONE_DANGER: i32 = 2;
const TONE_WARNING: i32 = 3;
const STATUS_MUTED: i32 = 1;

pub fn bind(ui: &Ui, window: &MainWindow) {
    let state = window.global::<MonitorState>();
    {
        let ui = ui.clone();
        state.on_open_gate(move |index| open_gate(&ui, index));
    }
    {
        let ui = ui.clone();
        state.on_view_member(move || view_member(&ui));
    }
}

pub fn refresh(ui: &Ui) {
    let task_ui = ui.clone();
    let apply_ui = ui.clone();
    ui.spawn(
        async move {
            let dashboard = dashboard_controller::load(&task_ui.ctx).await;
            if let Ok(dashboard) = &dashboard {
                let mut session = task_ui.session();
                session.gate_activity = dashboard.gates.clone();
                session.scan_member = dashboard.last_scan.as_ref().and_then(|scan| scan.member_id);
            }
            dashboard
        },
        move |window, result| match result {
            Ok(dashboard) => show(&apply_ui, window, &dashboard),
            Err(error) => show_message(window, error.to_string(), true),
        },
    );
}

pub fn update_device(ui: &Ui, status: DeviceStatus) {
    {
        let mut session = ui.session();
        let merged = merge_status(session.devices.get(&status.device_sn), status);
        session.devices.insert(merged.device_sn.clone(), merged);
    }
    let apply_ui = ui.clone();
    ui.update(move |window| show_devices(&apply_ui, window));
}

fn show(ui: &Ui, window: &MainWindow, dashboard: &Dashboard) {
    let today = timestamp::date_part(&dashboard.now);
    let state = window.global::<MonitorState>();
    state.set_stats(model(stats(&dashboard.stats)));
    state.set_logs(model(
        dashboard
            .logs
            .iter()
            .map(|log| log_row(log, &today))
            .collect(),
    ));
    state.set_last_scan(scan_card(
        dashboard.last_scan.as_ref(),
        dashboard.open_since.as_deref(),
    ));
    show_devices(ui, window);
}

fn show_devices(ui: &Ui, window: &MainWindow) {
    let (devices, gates) = {
        let session = ui.session();
        let devices: Vec<DeviceRow> = session.devices.values().map(device_row).collect();
        let gates: Vec<GateCard> = session
            .gate_activity
            .iter()
            .map(|(gate, activity)| gate_card(gate, activity.as_ref(), &session.devices))
            .collect();
        (devices, gates)
    };
    let state = window.global::<MonitorState>();
    state.set_devices(model(devices));
    state.set_gates(model(gates));
}

fn open_gate(ui: &Ui, index: i32) {
    let (gate, user_id) = {
        let session = ui.session();
        let gate = usize::try_from(index)
            .ok()
            .and_then(|index| session.gate_activity.get(index))
            .map(|(gate, _)| gate.clone());
        (gate, session.user_id)
    };
    let (Some(gate), Some(user_id)) = (gate, user_id) else {
        return;
    };
    let ctx = ui.ctx.clone();
    ui.spawn(
        async move {
            gate_controller::open_manually(&ctx, gate.gate_id, user_id)
                .await
                .map(|_| gate.gate_name)
        },
        |window, result| match result {
            Ok(name) => show_message(window, format!("Perintah buka dikirim ke {name}"), false),
            Err(error) => show_message(window, error.to_string(), true),
        },
    );
}

fn view_member(ui: &Ui) {
    let Some(member_id) = ui.session().scan_member else {
        return;
    };
    ui.update(|window| {
        let app = window.global::<AppState>();
        app.set_page(PAGE_MEMBER);
    });
    member::refresh(ui);
    member::select_id(ui, member_id);
}

fn show_message(window: &MainWindow, message: String, is_error: bool) {
    let state = window.global::<MonitorState>();
    state.set_message(message.into());
    state.set_message_error(is_error);
}

fn stats(stats: &DailyStats) -> Vec<StatItem> {
    let item = |label: &str, value: i64, note: &str, tone: i32| StatItem {
        label: label.into(),
        value: value.to_string().into(),
        note: note.into(),
        tone,
    };
    vec![
        item(
            "Kendaraan di dalam",
            stats.inside,
            "sesi parkir terbuka",
            TONE_NEUTRAL,
        ),
        item(
            "Masuk hari ini",
            stats.entries,
            "sesi dibuka di gate IN",
            TONE_NEUTRAL,
        ),
        item(
            "Keluar hari ini",
            stats.exits,
            "sesi ditutup di gate OUT",
            TONE_NEUTRAL,
        ),
        item(
            "Ditolak hari ini",
            stats.denied,
            "akses ditolak di semua gate",
            TONE_DANGER,
        ),
    ]
}

fn gate_card(
    gate: &Gate,
    activity: Option<&GateActivity>,
    devices: &BTreeMap<String, DeviceStatus>,
) -> GateCard {
    let device = devices.get(&gate.device_sn);
    let (state, note, tone) = if !gate.is_active {
        ("Nonaktif", "gate tidak menerima kartu", TONE_NEUTRAL)
    } else {
        match device {
            None => (
                "Belum ada laporan",
                "menunggu status perangkat",
                TONE_NEUTRAL,
            ),
            Some(device) if !device.online => ("Offline", "perangkat terputus", TONE_DANGER),
            Some(device) => device
                .gate_states
                .iter()
                .find(|(gate_sn, _)| *gate_sn == gate.gate_sn)
                .map(|(_, state)| format::device_gate_state(state))
                .unwrap_or(("Online", "perangkat terhubung", TONE_NEUTRAL)),
        }
    };
    GateCard {
        name: gate.gate_name.as_str().into(),
        detail: format!("{} · {}", gate.gate_sn, gate.device_sn).into(),
        is_in: gate.gate_type == GateType::In,
        state: state.into(),
        note: note.into(),
        tone,
        activity: activity
            .map(|activity| format!("Aktivitas terakhir {}", format::clock(&activity.scanned_at)))
            .unwrap_or_else(|| "Belum ada aktivitas".to_owned())
            .into(),
        can_open: gate.is_active && device.is_none_or(|device| device.online),
    }
}

fn scan_card(scan: Option<&ScanDetail>, open_since: Option<&str>) -> ScanCard {
    let Some(scan) = scan else {
        return ScanCard::default();
    };
    let granted = scan.result == AccessResult::Granted;
    let headline = match (granted, scan.gate_type) {
        (true, GateType::In) => "✓ Diizinkan masuk".to_owned(),
        (true, GateType::Out) => "✓ Diizinkan keluar".to_owned(),
        (false, _) => format!("✕ {}", format::deny_reason(scan.reason)),
    };
    let subline = if granted {
        format!(
            "{} · status: {}",
            scan.gate_name,
            format::gate_status(scan.gate_status)
        )
    } else {
        format!("{} · akses ditolak", scan.gate_name)
    };
    let name = scan.member_name.clone();
    let note = match (scan.member_active, scan.anti_passback) {
        (None, _) => "Kartu belum terdaftar sebagai member".to_owned(),
        (Some(active), passback) => {
            let mut note = if active {
                "Member aktif"
            } else {
                "Member nonaktif"
            }
            .to_owned();
            if passback == Some(true) {
                note.push_str(" · anti-passback");
            }
            note
        }
    };
    ScanCard {
        present: true,
        granted,
        time: format::clock(&scan.scanned_at).into(),
        headline: headline.into(),
        subline: subline.into(),
        has_member: name.is_some(),
        initials: name
            .as_deref()
            .map(format::initials)
            .unwrap_or_else(|| "?".to_owned())
            .into(),
        name: name
            .unwrap_or_else(|| "Kartu tidak dikenal".to_owned())
            .into(),
        note: note.into(),
        plate: format::dash(scan.plate_number.as_deref()).into(),
        card: format::dash(scan.card_id.as_deref()).into(),
        expiry: match (&scan.member_id, scan.expired_at.as_deref()) {
            (None, _) => format::dash(None),
            (Some(_), None) => "Tanpa batas".to_owned(),
            (Some(_), Some(expired_at)) => format::date(expired_at),
        }
        .into(),
        phone: format::dash(scan.phone.as_deref()).into(),
        session: match (scan.member_id, open_since) {
            (None, _) => format::dash(None),
            (Some(_), Some(since)) => format!("Dibuka {}", format::hour_minute(since)),
            (Some(_), None) => "Tidak ada sesi terbuka".to_owned(),
        }
        .into(),
    }
}

fn log_row(log: &LogEntry, today: &str) -> LogRow {
    let granted = log.result == AccessResult::Granted;
    let result = if granted {
        "✓ Diizinkan".to_owned()
    } else {
        format!("✕ {}", format::deny_reason(log.reason))
    };
    let status_tone = match log.gate_status {
        None => STATUS_MUTED,
        Some(GateStatus::Timeout) => TONE_WARNING,
        Some(_) => TONE_NEUTRAL,
    };
    LogRow {
        time: format::log_time(&log.scanned_at, today).into(),
        gate: log.gate_name.as_str().into(),
        card: format::dash(log.card_id.as_deref()).into(),
        member: format::dash(log.member_name.as_deref()).into(),
        source: format::source(log.source).into(),
        result: result.into(),
        granted,
        status: match log.gate_status {
            None => format::dash(None),
            Some(_) => format::gate_status(log.gate_status).to_owned(),
        }
        .into(),
        status_tone,
    }
}

fn merge_status(previous: Option<&DeviceStatus>, status: DeviceStatus) -> DeviceStatus {
    let Some(previous) = previous.filter(|_| status.online) else {
        return status;
    };
    DeviceStatus {
        ip: status.ip.or_else(|| previous.ip.clone()),
        fw: status.fw.or_else(|| previous.fw.clone()),
        rssi: status.rssi.or(previous.rssi),
        gate_states: if status.gate_states.is_empty() {
            previous.gate_states.clone()
        } else {
            status.gate_states
        },
        ..status
    }
}

fn device_row(status: &DeviceStatus) -> DeviceRow {
    let mut details = vec![if status.online { "online" } else { "offline" }.to_owned()];
    if status.online {
        details.extend(status.ip.clone());
        details.extend(status.fw.as_ref().map(|fw| format!("FW {fw}")));
        details.extend(status.rssi.map(|rssi| format!("{rssi} dBm")));
    }
    DeviceRow {
        device_sn: status.device_sn.as_str().into(),
        online: status.online,
        detail: details.join(" · ").into(),
    }
}
