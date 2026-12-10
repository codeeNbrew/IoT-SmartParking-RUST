use slint::{ComponentHandle, ModelRc, VecModel};

use crate::controllers::gate_controller::{self, DeviceStatus};
use crate::models::access_log::LogEntry;
use crate::{DeviceRow, MainWindow, MonitorState};

use super::{Ui, format, table};

pub fn bind(ui: &Ui, window: &MainWindow, broker: String) {
    let state = window.global::<MonitorState>();
    state.set_broker(broker.into());
    let ui = ui.clone();
    state.on_open_gate(move |index| open_gate(&ui, index));
}

pub fn show_broker(ui: &Ui, connected: bool) {
    ui.update(move |window| {
        window
            .global::<MonitorState>()
            .set_broker_connected(connected);
    });
}

pub fn refresh_logs(ui: &Ui) {
    let ctx = ui.ctx.clone();
    ui.spawn(
        async move { gate_controller::recent_logs(&ctx).await },
        |window, result| {
            let state = window.global::<MonitorState>();
            match result {
                Ok(logs) => state.set_logs(table(logs.iter().map(log_row).collect())),
                Err(error) => show_message(window, error.to_string(), true),
            }
        },
    );
}

pub fn update_device(ui: &Ui, status: DeviceStatus) {
    let rows = {
        let mut session = ui.session();
        let merged = merge_status(session.devices.get(&status.device_sn), status);
        session.devices.insert(merged.device_sn.clone(), merged);
        session.devices.values().map(device_row).collect::<Vec<_>>()
    };
    ui.update(move |window| {
        window
            .global::<MonitorState>()
            .set_devices(ModelRc::new(VecModel::from(rows)));
    });
}

fn open_gate(ui: &Ui, index: i32) {
    let user_id = ui.session().user_id;
    let (Some(gate), Some(user_id)) = (ui.active_gate(index), user_id) else {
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

fn show_message(window: &MainWindow, message: String, is_error: bool) {
    let state = window.global::<MonitorState>();
    state.set_message(message.into());
    state.set_message_error(is_error);
}

fn merge_status(previous: Option<&DeviceStatus>, status: DeviceStatus) -> DeviceStatus {
    let Some(previous) = previous.filter(|_| status.online) else {
        return status;
    };
    DeviceStatus {
        ip: status.ip.or_else(|| previous.ip.clone()),
        fw: status.fw.or_else(|| previous.fw.clone()),
        rssi: status.rssi.or(previous.rssi),
        ..status
    }
}

fn device_row(status: &DeviceStatus) -> DeviceRow {
    let mut details = Vec::new();
    if let Some(ip) = &status.ip {
        details.push(format!("IP {ip}"));
    }
    if let Some(fw) = &status.fw {
        details.push(format!("FW {fw}"));
    }
    if let Some(rssi) = status.rssi {
        details.push(format!("RSSI {rssi} dBm"));
    }
    details.extend(
        status
            .gate_states
            .iter()
            .map(|(gate_sn, state)| format!("{gate_sn}: {state}")),
    );
    DeviceRow {
        device_sn: status.device_sn.clone().into(),
        online: status.online,
        detail: details.join(" · ").into(),
    }
}

fn log_row(log: &LogEntry) -> Vec<String> {
    vec![
        format::time(&log.scanned_at),
        log.gate_name.clone(),
        format::or_dash(log.card_id.as_deref()),
        format::or_dash(log.member_name.as_deref()),
        format::source(log.source).to_owned(),
        format::result(log.result).to_owned(),
        format::deny_reason(log.reason).to_owned(),
        format::gate_status(log.gate_status).to_owned(),
    ]
}
