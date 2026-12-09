use slint::ComponentHandle;

use crate::controllers::enroll_controller::{self, EnrollUpdate};
use crate::controllers::{current_time, member_controller};
use crate::models::member::{Member, MemberInput};
use crate::{MainWindow, MemberState};

use super::{Ui, format, table};

const DATE_INPUT: &str = "%Y-%m-%d";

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
    let keyword = ui.session().member_keyword.clone();
    ui.spawn(
        async move {
            let members = member_controller::search(&task_ui.ctx, &keyword).await;
            if let Ok(members) = &members {
                task_ui.session().member_ids = members.iter().map(|m| m.member_id).collect();
            }
            members
        },
        |window, result| match result {
            Ok(members) => window
                .global::<MemberState>()
                .set_rows(table(members.iter().map(member_row).collect())),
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
                    .map(|now| now.format(DATE_INPUT).to_string())
                    .unwrap_or_default(),
                ..MemberInput::default()
            };
            let state = window.global::<MemberState>();
            fill_form(&state, &input);
            state.set_editing(false);
            state.set_message("".into());
        },
    );
}

pub fn show_enroll(ui: &Ui, update: EnrollUpdate) {
    ui.update(move |window| {
        let state = window.global::<MemberState>();
        let (enrolling, status) = match update {
            EnrollUpdate::Waiting {
                gate_name,
                timeout_secs,
            } => (
                true,
                format!("Tempelkan kartu di {gate_name} dalam {timeout_secs} detik"),
            ),
            EnrollUpdate::CardRead(card_id) => {
                let status = format!("Kartu terbaca: {card_id}");
                state.set_card_id(card_id.into());
                (false, status)
            }
            EnrollUpdate::Rejected(rejection) => (
                false,
                format!("Kartu ditolak: {}", format::enroll_rejection(rejection)),
            ),
            EnrollUpdate::TimedOut => (false, "Waktu baca kartu habis".to_owned()),
            EnrollUpdate::Busy => (false, "Gate sedang sibuk, coba lagi".to_owned()),
            EnrollUpdate::Cancelled => (false, "Baca kartu dibatalkan".to_owned()),
        };
        state.set_enrolling(enrolling);
        state.set_enroll_status(status.into());
    });
}

fn select(ui: &Ui, row: i32) {
    let member_id = usize::try_from(row)
        .ok()
        .and_then(|row| ui.session().member_ids.get(row).copied());
    let Some(member_id) = member_id else {
        return;
    };
    ui.session().selected_member = Some(member_id);
    let ctx = ui.ctx.clone();
    ui.spawn(
        async move { member_controller::find(&ctx, member_id).await },
        |window, result| match result {
            Ok(Some(member)) => {
                let state = window.global::<MemberState>();
                fill_form(&state, &MemberInput::from_member(&member));
                state.set_editing(true);
                state.set_message("".into());
            }
            Ok(None) => {}
            Err(error) => show_message(window, error.to_string(), true),
        },
    );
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
                window
                    .global::<MemberState>()
                    .set_enroll_status(error.to_string().into());
            }
        },
    );
}

fn cancel_enroll(ui: &Ui) {
    if let Err(error) = enroll_controller::cancel(&ui.ctx) {
        let message = error.to_string();
        ui.update(move |window| {
            window
                .global::<MemberState>()
                .set_enroll_status(message.into());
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

fn member_row(member: &Member) -> Vec<String> {
    vec![
        member.name.clone(),
        member.card_id.clone(),
        format::or_dash(member.plate_number.as_deref()),
        format::yes_no(member.is_active),
        member
            .expired_at
            .as_deref()
            .map(format::date)
            .unwrap_or_else(|| "Tanpa batas".to_owned()),
    ]
}
