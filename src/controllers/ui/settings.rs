use slint::ComponentHandle;

use crate::controllers::{auth_controller, gate_controller, settings_controller};
use crate::models::gate::{Gate, GateInput, GateType};
use crate::models::setting::SettingsInput;
use crate::{MainWindow, MemberState, MonitorState, SettingsState};

use super::{Ui, format, strings, table};

const GATE_TYPE_OUT_INDEX: i32 = 1;

pub fn bind(ui: &Ui, window: &MainWindow) {
    let state = window.global::<SettingsState>();
    {
        let ui = ui.clone();
        state.on_save_settings(move || save_settings(&ui));
    }
    {
        let ui = ui.clone();
        state.on_select_gate(move |row| select_gate(&ui, row));
    }
    {
        let ui = ui.clone();
        state.on_new_gate(move || new_gate(&ui));
    }
    {
        let ui = ui.clone();
        state.on_save_gate(move || save_gate(&ui));
    }
    {
        let ui = ui.clone();
        state.on_change_password(move |old, new, confirmation| {
            change_password(&ui, old.into(), new.into(), confirmation.into());
        });
    }
}

pub fn load(ui: &Ui) {
    let ctx = ui.ctx.clone();
    ui.spawn(
        async move { settings_controller::load(&ctx).await },
        |window, result| match result {
            Ok(settings) => fill_settings(window, &SettingsInput::from_settings(&settings)),
            Err(error) => show_message(window, error.to_string(), true),
        },
    );
}

pub fn refresh_gates(ui: &Ui) {
    let task_ui = ui.clone();
    ui.spawn(
        async move {
            let gates = gate_controller::list_gates(&task_ui.ctx).await;
            if let Ok(gates) = &gates {
                task_ui.session().gates = gates.clone();
            }
            gates
        },
        |window, result| match result {
            Ok(gates) => show_gates(window, &gates),
            Err(error) => show_message(window, error.to_string(), true),
        },
    );
}

fn show_gates(window: &MainWindow, gates: &[Gate]) {
    let active: Vec<String> = gates
        .iter()
        .filter(|gate| gate.is_active)
        .map(format::gate_label)
        .collect();
    window
        .global::<MonitorState>()
        .set_gates(strings(active.clone()));
    window.global::<MemberState>().set_gates(strings(active));
    window
        .global::<SettingsState>()
        .set_gate_rows(table(gates.iter().map(gate_row).collect()));
}

fn save_settings(ui: &Ui) {
    let Some(window) = ui.window.upgrade() else {
        return;
    };
    let state = window.global::<SettingsState>();
    let input = SettingsInput {
        timezone_offset: state.get_timezone_offset().into(),
        mqtt_host: state.get_mqtt_host().into(),
        mqtt_port: state.get_mqtt_port().into(),
        enroll_timeout: state.get_enroll_timeout().into(),
    };
    let ctx = ui.ctx.clone();
    ui.spawn(
        async move { settings_controller::save(&ctx, input).await },
        |window, result| match result {
            Ok(settings) => {
                fill_settings(window, &SettingsInput::from_settings(&settings));
                show_message(
                    window,
                    "Pengaturan tersimpan. Perubahan host/port MQTT berlaku setelah aplikasi dibuka ulang."
                        .to_owned(),
                    false,
                );
            }
            Err(error) => show_message(window, error.to_string(), true),
        },
    );
}

fn select_gate(ui: &Ui, row: i32) {
    let gate = usize::try_from(row)
        .ok()
        .and_then(|row| ui.session().gates.get(row).cloned());
    let Some(gate) = gate else {
        return;
    };
    ui.session().selected_gate = Some(gate.gate_id);
    ui.update(move |window| {
        let state = window.global::<SettingsState>();
        state.set_gate_name(gate.gate_name.into());
        state.set_gate_sn(gate.gate_sn.into());
        state.set_device_sn(gate.device_sn.into());
        state.set_gate_type_index(match gate.gate_type {
            GateType::In => 0,
            GateType::Out => GATE_TYPE_OUT_INDEX,
        });
        state.set_gate_active(gate.is_active);
        state.set_gate_editing(true);
    });
}

fn new_gate(ui: &Ui) {
    ui.session().selected_gate = None;
    ui.update(|window| {
        let state = window.global::<SettingsState>();
        state.set_gate_name("".into());
        state.set_gate_sn("".into());
        state.set_device_sn("".into());
        state.set_gate_type_index(0);
        state.set_gate_active(true);
        state.set_gate_editing(false);
    });
}

fn save_gate(ui: &Ui) {
    let Some(window) = ui.window.upgrade() else {
        return;
    };
    let state = window.global::<SettingsState>();
    let input = GateInput {
        gate_name: state.get_gate_name().into(),
        gate_sn: state.get_gate_sn().into(),
        device_sn: state.get_device_sn().into(),
        gate_type: if state.get_gate_type_index() == GATE_TYPE_OUT_INDEX {
            GateType::Out
        } else {
            GateType::In
        },
        is_active: state.get_gate_active(),
    };
    let gate_id = ui.session().selected_gate;
    let task_ui = ui.clone();
    let apply_ui = ui.clone();
    ui.spawn(
        async move {
            let saved = settings_controller::save_gate(&task_ui.ctx, gate_id, input).await;
            if let Ok(id) = saved {
                task_ui.session().selected_gate = Some(id);
            }
            saved
        },
        move |window, result| match result {
            Ok(_) => {
                window.global::<SettingsState>().set_gate_editing(true);
                show_message(window, "Gate tersimpan".to_owned(), false);
                refresh_gates(&apply_ui);
            }
            Err(error) => show_message(window, error.to_string(), true),
        },
    );
}

fn change_password(ui: &Ui, old: String, new: String, confirmation: String) {
    let Some(user_id) = ui.session().user_id else {
        return;
    };
    let ctx = ui.ctx.clone();
    ui.spawn(
        async move {
            auth_controller::change_password(&ctx, user_id, &old, &new, &confirmation).await
        },
        |window, result| match result {
            Ok(()) => show_message(window, "Password berhasil diganti".to_owned(), false),
            Err(error) => show_message(window, error.to_string(), true),
        },
    );
}

fn fill_settings(window: &MainWindow, input: &SettingsInput) {
    let state = window.global::<SettingsState>();
    state.set_timezone_offset(input.timezone_offset.as_str().into());
    state.set_mqtt_host(input.mqtt_host.as_str().into());
    state.set_mqtt_port(input.mqtt_port.as_str().into());
    state.set_enroll_timeout(input.enroll_timeout.as_str().into());
}

fn show_message(window: &MainWindow, message: String, is_error: bool) {
    let state = window.global::<SettingsState>();
    state.set_message(message.into());
    state.set_message_error(is_error);
}

fn gate_row(gate: &Gate) -> Vec<String> {
    vec![
        gate.gate_name.clone(),
        gate.gate_sn.clone(),
        gate.device_sn.clone(),
        format::gate_type(gate.gate_type).to_owned(),
        format::yes_no(gate.is_active),
    ]
}
