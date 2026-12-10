use slint::ComponentHandle;

use crate::controllers::current_time;
use crate::controllers::transaction_controller::{
    self, SEARCH_LIMIT, TransactionFilter, TransactionPage,
};
use crate::models::timestamp;
use crate::models::transaction::{self, SessionFilter, TransactionEntry};
use crate::{MainWindow, TransactionState, TrxRow};

use super::{Ui, format, model};

pub fn bind(ui: &Ui, window: &MainWindow) {
    let ui = ui.clone();
    window
        .global::<TransactionState>()
        .on_search(move || refresh(&ui));
}

pub fn reset(ui: &Ui) {
    let ctx = ui.ctx.clone();
    let apply_ui = ui.clone();
    ui.spawn(
        async move { current_time(&ctx.pool).await },
        move |window, now| {
            let today = now
                .map(|now| now.format(timestamp::DATE_FORMAT).to_string())
                .unwrap_or_default();
            let state = window.global::<TransactionState>();
            state.set_date_from(today.as_str().into());
            state.set_date_until(today.into());
            state.set_status_index(0);
            state.set_keyword("".into());
            search(&apply_ui, read_filter(window));
        },
    );
}

pub fn refresh(ui: &Ui) {
    let apply_ui = ui.clone();
    ui.update(move |window| search(&apply_ui, read_filter(window)));
}

fn search(ui: &Ui, filter: TransactionFilter) {
    let ctx = ui.ctx.clone();
    ui.spawn(
        async move { transaction_controller::search(&ctx, &filter).await },
        |window, result| {
            if let Ok(page) = result {
                show(window, &page);
            }
        },
    );
}

fn read_filter(window: &MainWindow) -> TransactionFilter {
    let state = window.global::<TransactionState>();
    TransactionFilter {
        keyword: state.get_keyword().into(),
        date_from: state.get_date_from().into(),
        date_until: state.get_date_until().into(),
        status: match state.get_status_index() {
            1 => SessionFilter::Inside,
            2 => SessionFilter::Exited,
            _ => SessionFilter::All,
        },
    }
}

fn show(window: &MainWindow, page: &TransactionPage) {
    let summary = transaction::summarize(&page.entries);
    let state = window.global::<TransactionState>();
    state.set_rows(model(
        page.entries
            .iter()
            .map(|entry| trx_row(entry, &page.now))
            .collect(),
    ));
    state.set_total(summary.total.to_string().into());
    state.set_inside(summary.inside.to_string().into());
    state.set_average(format::duration(summary.average_minutes).into());
    let footer = if i64::try_from(summary.total).is_ok_and(|total| total >= SEARCH_LIMIT) {
        format!("Menampilkan {SEARCH_LIMIT} sesi terbaru, persempit filter untuk melihat lainnya")
    } else {
        format!("Menampilkan {} sesi", summary.total)
    };
    state.set_footer(footer.into());
}

fn trx_row(entry: &TransactionEntry, now: &str) -> TrxRow {
    TrxRow {
        member: entry.member_name.as_str().into(),
        card: entry.card_id.as_str().into(),
        plate: format::dash(entry.plate_number.as_deref()).into(),
        in_gate: entry.in_gate_name.as_str().into(),
        in_time: format::short_time(&entry.in_time).into(),
        out_gate: format::dash(entry.out_gate_name.as_deref()).into(),
        out_time: entry
            .out_time
            .as_deref()
            .map(format::short_time)
            .unwrap_or_default()
            .into(),
        inside: entry.out_time.is_none(),
        duration: format::duration(entry.duration_minutes(now)).into(),
    }
}
