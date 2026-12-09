use slint::ComponentHandle;

use crate::controllers::transaction_controller;
use crate::models::transaction::TransactionEntry;
use crate::{MainWindow, TransactionState};

use super::{Ui, format, table};

pub fn bind(ui: &Ui, window: &MainWindow) {
    let ui = ui.clone();
    window
        .global::<TransactionState>()
        .on_search(move |keyword| {
            ui.session().transaction_keyword = keyword.into();
            refresh(&ui);
        });
}

pub fn refresh(ui: &Ui) {
    let ctx = ui.ctx.clone();
    let keyword = ui.session().transaction_keyword.clone();
    ui.spawn(
        async move { transaction_controller::search(&ctx, &keyword).await },
        |window, result| {
            if let Ok(entries) = result {
                window
                    .global::<TransactionState>()
                    .set_rows(table(entries.iter().map(transaction_row).collect()));
            }
        },
    );
}

fn transaction_row(entry: &TransactionEntry) -> Vec<String> {
    vec![
        entry.member_name.clone(),
        entry.card_id.clone(),
        format::or_dash(entry.plate_number.as_deref()),
        entry.in_gate_name.clone(),
        format::time(&entry.in_time),
        format::or_dash(entry.out_gate_name.as_deref()),
        entry
            .out_time
            .as_deref()
            .map(format::time)
            .unwrap_or_else(|| "Masih di dalam".to_owned()),
    ]
}
