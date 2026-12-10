use slint::ComponentHandle;

use crate::controllers::{auth_controller, gate_controller, settings_controller};
use crate::models::gate::{Gate, GateInput, GateType};
use crate::models::setting::SettingsInput;
use crate::{GateRow, MainWindow, MemberState, SettingsState};

use super::{Ui, format, model, strings};

const GATE_TYPE_OUT_INDEX: i32 = 1;
const TARGET_GENERAL: i32 = 0;
const TARGET_PASSWORD: i32 = 1;
const TARGET_GATE: i32 = 2;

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
    let task_ui = ui.clone();
    ui.spawn(
        async move {
            let settings = settings_controller::load(&task_ui.ctx).await;
            if let Ok(settings) = &settings {
                task_ui.session().offset = Some(settings.timezone_offset);
            }
            settings
        },
        |window, result| match result {
            Ok(settings) => fill_settings(window, &SettingsInput::from_settings(&settings)),
            Err(error) => show_message(window, TARGET_GENERAL, error.to_string(), true),
        },
    );
}

pub fn refresh_gates(ui: &Ui) {
    let task_ui = ui.clone();
    let apply_ui = ui.clone();
    ui.spawn(
        async move {
            let gates = gate_controller::list_gates(&task_ui.ctx).await;
            if let Ok(gates) = &gates {
                task_ui.session().gates = gates.clone();
            }
            gates
        },
        move |window, result| match result {
            Ok(gates) => show_gates(&apply_ui, window, &gates),
            Err(error) => show_message(window, TARGET_GATE, error.to_string(), true),
        },
    );
}

fn show_gates(ui: &Ui, window: &MainWindow, gates: &[Gate]) {
    let active: Vec<String> = gates
        .iter()
        .filter(|gate| gate.is_active)
        .map(format::gate_label)
        .collect();
    let member = window.global::<MemberState>();
    if usize::try_from(member.get_enroll_gate()).map_or(true, |index| index >= active.len()) {
        member.set_enroll_gate(0);
    }
    member.set_gates(strings(active));
    let selected = ui.session().selected_gate;
    let state = window.global::<SettingsState>();
    state.set_gate_rows(model(gates.iter().map(gate_row).collect()));
    state.set_selected_gate(
        selected
            .and_then(|id| gates.iter().position(|gate| gate.gate_id == id))
            .and_then(|row| i32::try_from(row).ok())
            .unwrap_or(-1),
    );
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
    let task_ui = ui.clone();
    ui.spawn(
        async move {
            let saved = settings_controller::save(&task_ui.ctx, input).await;
            if let Ok(settings) = &saved {
                task_ui.session().offset = Some(settings.timezone_offset);
            }
            saved
        },
        |window, result| match result {
            Ok(settings) => {
                fill_settings(window, &SettingsInput::from_settings(&settings));
                show_message(
                    window,
                    TARGET_GENERAL,
                    "Pengaturan tersimpan".to_owned(),
                    false,
                );
            }
            Err(error) => show_message(window, TARGET_GENERAL, error.to_string(), true),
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
        clear_message(&state, TARGET_GATE);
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
        clear_message(&state, TARGET_GATE);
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
                show_message(window, TARGET_GATE, "Gate tersimpan".to_owned(), false);
                refresh_gates(&apply_ui);
                super::dashboard::refresh(&apply_ui);
            }
            Err(error) => show_message(window, TARGET_GATE, error.to_string(), true),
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
            Ok(()) => show_message(
                window,
                TARGET_PASSWORD,
                "Password berhasil diganti".to_owned(),
                false,
            ),
            Err(error) => show_message(window, TARGET_PASSWORD, error.to_string(), true),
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

fn show_message(window: &MainWindow, target: i32, message: String, is_error: bool) {
    let state = window.global::<SettingsState>();
    state.set_message(message.into());
    state.set_message_error(is_error);
    state.set_message_target(target);
}

fn clear_message(state: &SettingsState<'_>, target: i32) {
    if state.get_message_target() == target {
        state.set_message("".into());
    }
}

fn gate_row(gate: &Gate) -> GateRow {
    GateRow {
        name: gate.gate_name.as_str().into(),
        gate_sn: gate.gate_sn.as_str().into(),
        device_sn: gate.device_sn.as_str().into(),
        is_in: gate.gate_type == GateType::In,
        active: gate.is_active,
    }
}
