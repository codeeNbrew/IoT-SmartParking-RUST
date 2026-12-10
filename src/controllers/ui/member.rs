use slint::ComponentHandle;

use crate::controllers::enroll_controller::{self, EnrollUpdate};
use crate::controllers::{current_time, member_controller};
use crate::models::member::{Member, MemberInput};
use crate::models::timestamp;
use crate::{MainWindow, MemberRow, MemberState};

use super::{Ui, format, model};

const TONE_NEUTRAL: i32 = 0;
const TONE_SUCCESS: i32 = 1;
const TONE_WARNING: i32 = 3;
const TONE_ERROR: i32 = 5;

pub fn bind(ui: &Ui, window: &MainWindow) {
    let state = window.global::<MemberState>();
    {
        let ui = ui.clone();
        state.on_search(move |keyword| {
            ui.session().member_keyword = keyword.into();
            refresh(&ui);
        });
    }
    {
        let ui = ui.clone();
        state.on_select(move |row| select(&ui, row));
    }
    {
        let ui = ui.clone();
        state.on_new_member(move || new_member(&ui));
    }
    {
        let ui = ui.clone();
        state.on_save(move || save(&ui));
    }
    {
        let ui = ui.clone();
        state.on_start_enroll(move |index| start_enroll(&ui, index));
    }
    {
        let ui = ui.clone();
        state.on_cancel_enroll(move || cancel_enroll(&ui));
    }
}

pub fn refresh(ui: &Ui) {
    let task_ui = ui.clone();
    let apply_ui = ui.clone();
    let keyword = ui.session().member_keyword.clone();
    ui.spawn(
        async move {
            let ctx = &task_ui.ctx;
            let members = member_controller::search(ctx, &keyword).await?;
            let summary = member_controller::summary(ctx).await?;
            let now = current_time(&ctx.pool).await?;
            task_ui.session().member_ids = members.iter().map(|m| m.member_id).collect();
            let rows: Vec<MemberRow> = members.iter().map(|m| member_row(m, now)).collect();
            Ok::<_, crate::controllers::ControllerError>((rows, summary))
        },
        move |window, result| match result {
            Ok((rows, (total, active))) => {
                let state = window.global::<MemberState>();
                state.set_rows(model(rows));
                state.set_summary(format!("{total} member terdaftar · {active} aktif").into());
                state.set_selected_row(selected_row(&apply_ui));
            }
            Err(error) => show_message(window, error.to_string(), true),
        },
    );
}

pub fn new_member(ui: &Ui) {
    ui.session().selected_member = None;
    let ctx = ui.ctx.clone();
    ui.spawn(
        async move { current_time(&ctx.pool).await },
        |window, now| {
            let input = MemberInput {
                is_active: true,
                anti_passback: true,
                active_date: now
                    .map(|now| now.format(timestamp::DATE_FORMAT).to_string())
                    .unwrap_or_default(),
                ..MemberInput::default()
            };
            let state = window.global::<MemberState>();
            fill_form(&state, &input);
            state.set_editing(false);
            state.set_selected_row(-1);
            state.set_updated("".into());
            state.set_message("".into());
        },
    );
}

pub fn select_id(ui: &Ui, member_id: i64) {
    ui.session().selected_member = Some(member_id);
    let ctx = ui.ctx.clone();
    let apply_ui = ui.clone();
    ui.spawn(
        async move { member_controller::find(&ctx, member_id).await },
        move |window, result| match result {
            Ok(Some(member)) => {
                let state = window.global::<MemberState>();
                fill_form(&state, &MemberInput::from_member(&member));
                state.set_editing(true);
                state.set_updated(format::date(&member.updated_at).into());
                state.set_selected_row(selected_row(&apply_ui));
                state.set_message("".into());
            }
            Ok(None) => {}
            Err(error) => show_message(window, error.to_string(), true),
        },
    );
}

pub fn show_enroll(ui: &Ui, update: EnrollUpdate) {
    ui.update(move |window| {
        let state = window.global::<MemberState>();
        let (status, tone) = match update {
            EnrollUpdate::Waiting {
                gate_name,
                timeout_secs,
            } => {
                state.set_enroll_gate_name(gate_name.into());
                state.set_enroll_remaining(i32::try_from(timeout_secs).unwrap_or(i32::MAX));
                state.set_enrolling(true);
                return;
            }
            EnrollUpdate::CardRead(card_id) => {
                let status = format!("Kartu terbaca: {card_id}");
                state.set_card_id(card_id.into());
                (status, TONE_SUCCESS)
            }
            EnrollUpdate::Rejected(rejection) => (
                format!("Kartu ditolak: {}", format::enroll_rejection(rejection)),
                TONE_ERROR,
            ),
            EnrollUpdate::TimedOut => ("Waktu baca kartu habis".to_owned(), TONE_WARNING),
            EnrollUpdate::Busy => ("Gate sedang sibuk, coba lagi".to_owned(), TONE_WARNING),
            EnrollUpdate::Cancelled => ("Baca kartu dibatalkan".to_owned(), TONE_NEUTRAL),
        };
        state.set_enrolling(false);
        state.set_enroll_status(status.into());
        state.set_enroll_tone(tone);
    });
}

fn selected_row(ui: &Ui) -> i32 {
    let session = ui.session();
    session
        .selected_member
        .and_then(|id| session.member_ids.iter().position(|member| *member == id))
        .and_then(|row| i32::try_from(row).ok())
        .unwrap_or(-1)
}

fn select(ui: &Ui, row: i32) {
    let member_id = usize::try_from(row)
        .ok()
        .and_then(|row| ui.session().member_ids.get(row).copied());
    if let Some(member_id) = member_id {
        select_id(ui, member_id);
    }
}

fn save(ui: &Ui) {
    let Some(window) = ui.window.upgrade() else {
        return;
    };
    let input = read_form(&window.global::<MemberState>());
    let member_id = ui.session().selected_member;
    let task_ui = ui.clone();
    let apply_ui = ui.clone();
    ui.spawn(
        async move {
            let saved = member_controller::save(&task_ui.ctx, member_id, input).await;
            if let Ok(id) = saved {
                task_ui.session().selected_member = Some(id);
            }
            saved
        },
        move |window, result| match result {
            Ok(_) => {
                window.global::<MemberState>().set_editing(true);
                show_message(window, "Member tersimpan".to_owned(), false);
                refresh(&apply_ui);
            }
            Err(error) => show_message(window, error.to_string(), true),
        },
    );
}

fn start_enroll(ui: &Ui, index: i32) {
    let Some(gate) = ui.active_gate(index) else {
        return;
    };
    let ctx = ui.ctx.clone();
    ui.spawn(
        async move { enroll_controller::start(&ctx, gate.gate_id).await },
        |window, result| {
            if let Err(error) = result {
                let state = window.global::<MemberState>();
                state.set_enroll_status(error.to_string().into());
                state.set_enroll_tone(TONE_ERROR);
            }
        },
    );
}

fn cancel_enroll(ui: &Ui) {
    if let Err(error) = enroll_controller::cancel(&ui.ctx) {
        let message = error.to_string();
        ui.update(move |window| {
            let state = window.global::<MemberState>();
            state.set_enrolling(false);
            state.set_enroll_status(message.into());
            state.set_enroll_tone(TONE_ERROR);
        });
    }
}

fn show_message(window: &MainWindow, message: String, is_error: bool) {
    let state = window.global::<MemberState>();
    state.set_message(message.into());
    state.set_message_error(is_error);
}

fn fill_form(state: &MemberState<'_>, input: &MemberInput) {
    state.set_card_id(input.card_id.as_str().into());
    state.set_name(input.name.as_str().into());
    state.set_phone(input.phone.as_str().into());
    state.set_address(input.address.as_str().into());
    state.set_plate_number(input.plate_number.as_str().into());
    state.set_is_active(input.is_active);
    state.set_anti_passback(input.anti_passback);
    state.set_active_date(input.active_date.as_str().into());
    state.set_expired_date(input.expired_date.as_str().into());
}

fn read_form(state: &MemberState<'_>) -> MemberInput {
    MemberInput {
        card_id: state.get_card_id().into(),
        name: state.get_name().into(),
        phone: state.get_phone().into(),
        address: state.get_address().into(),
        plate_number: state.get_plate_number().into(),
        is_active: state.get_is_active(),
        anti_passback: state.get_anti_passback(),
        active_date: state.get_active_date().into(),
        expired_date: state.get_expired_date().into(),
    }
}

fn member_row(member: &Member, now: chrono::DateTime<chrono::FixedOffset>) -> MemberRow {
    let (status, tone) = format::member_status(member.status(now));
    MemberRow {
        name: member.name.as_str().into(),
        card: member.card_id.as_str().into(),
        plate: format::dash(member.plate_number.as_deref()).into(),
        status: status.into(),
        tone,
        expiry: member
            .expired_at
            .as_deref()
            .map(format::date)
            .unwrap_or_else(|| "Tanpa batas".to_owned())
            .into(),
        passback: format::yes_no(member.anti_passback).into(),
    }
}
