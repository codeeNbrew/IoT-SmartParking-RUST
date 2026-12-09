use crate::models::access_log::{
    self, AccessLog, AccessResult, AccessSource, GateEvent, GateStatus, LogEntry, NewAccessLog,
};
use crate::models::card_id::normalize_card_id;
use crate::models::gate::{self, Gate};
use crate::models::member::{self, DenyReason, Member, PassbackState};
use crate::models::timestamp;
use crate::models::transaction::{self, Passage};
use crate::services::mqtt_message::{
    Command, DeviceState, EventKind, EventMessage, GateReport, ScanMessage, StatusMessage,
};

use super::{AppContext, AppEvent, ControllerError, current_time};

const RECENT_LOG_LIMIT: i64 = 100;
const MANUAL_SEQ: u32 = 0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceStatus {
    pub device_sn: String,
    pub online: bool,
    pub ip: Option<String>,
    pub fw: Option<String>,
    pub rssi: Option<i32>,
    pub gate_states: Vec<(String, String)>,
}

pub async fn handle_scan(
    ctx: &AppContext,
    device_sn: &str,
    message: ScanMessage,
) -> Result<(), ControllerError> {
    let Some(gate) = active_gate(ctx, device_sn, &message.gate_sn).await? else {
        return Ok(());
    };
    let card_id = normalize_card_id(&message.card_id)
        .unwrap_or_else(|| message.card_id.trim().to_uppercase());
    let now = current_time(&ctx.pool).await?;
    let member = member::find_by_card_id(&ctx.pool, &card_id).await?;
    let passback = passback_state(ctx, member.as_ref()).await?;
    let decision = member::validate_scan(member.as_ref(), gate.gate_type, passback, now);
    let scanned_at = timestamp::format(now);
    let log_id = record_scan(ctx, &gate, card_id, member.as_ref(), decision, &scanned_at).await?;

    let command = match decision {
        Ok(()) => Command::open(&gate.gate_sn, message.seq, log_id),
        Err(reason) => Command::deny(&gate.gate_sn, message.seq, log_id, reason.as_str()),
    };
    ctx.send(&gate.device_sn, command)?;
    ctx.notify(AppEvent::LogsChanged);
    Ok(())
}

pub async fn handle_event(
    ctx: &AppContext,
    device_sn: &str,
    message: EventMessage,
) -> Result<(), ControllerError> {
    let (Some(event), Some(req_id)) = (gate_event(message.event), message.req_id) else {
        return Ok(());
    };
    let Some(gate) = active_gate(ctx, device_sn, &message.gate_sn).await? else {
        return Ok(());
    };
    let Some(log) = access_log::find_by_id(&ctx.pool, req_id)
        .await?
        .filter(|log| log.gate_id == gate.gate_id)
    else {
        return Ok(());
    };
    let Some(status) = access_log::next_gate_status(log.gate_status, event) else {
        return Ok(());
    };
    let now = timestamp::format(current_time(&ctx.pool).await?);
    apply_gate_status(ctx, &gate, &log, status, &now).await?;
    ctx.notify(AppEvent::LogsChanged);
    Ok(())
}

pub fn handle_status(ctx: &AppContext, device_sn: String, message: StatusMessage) {
    let gate_states = message
        .gates
        .into_iter()
        .filter_map(|report| match report {
            GateReport::Detail { gate_sn, state } => Some((gate_sn, state)),
            GateReport::Serial(_) => None,
        })
        .collect();
    ctx.notify(AppEvent::DeviceStatus(DeviceStatus {
        device_sn,
        online: message.state == DeviceState::Online,
        ip: message.ip,
        fw: message.fw,
        rssi: message.rssi,
        gate_states,
    }));
}

pub async fn open_manually(
    ctx: &AppContext,
    gate_id: i64,
    user_id: i64,
) -> Result<i64, ControllerError> {
    let gate = gate::find_by_id(&ctx.pool, gate_id)
        .await?
        .filter(|gate| gate.is_active)
        .ok_or(ControllerError::GateUnavailable)?;
    let log = NewAccessLog {
        gate_id: gate.gate_id,
        card_id: None,
        member_id: None,
        user_id: Some(user_id),
        source: AccessSource::Manual,
        result: AccessResult::Granted,
        reason: None,
        scanned_at: timestamp::format(current_time(&ctx.pool).await?),
    };
    let log_id = access_log::insert(&ctx.pool, &log).await?;
    ctx.send(
        &gate.device_sn,
        Command::open(&gate.gate_sn, MANUAL_SEQ, log_id),
    )?;
    ctx.notify(AppEvent::LogsChanged);
    Ok(log_id)
}

pub async fn list_gates(ctx: &AppContext) -> Result<Vec<Gate>, ControllerError> {
    Ok(gate::list_all(&ctx.pool).await?)
}

pub async fn recent_logs(ctx: &AppContext) -> Result<Vec<LogEntry>, ControllerError> {
    Ok(access_log::list_recent(&ctx.pool, RECENT_LOG_LIMIT).await?)
}

async fn active_gate(
    ctx: &AppContext,
    device_sn: &str,
    gate_sn: &str,
) -> Result<Option<Gate>, sqlx::Error> {
    let gate = gate::find_active_by_sn(&ctx.pool, gate_sn).await?;
    Ok(gate.filter(|gate| gate.device_sn == device_sn))
}

async fn passback_state(
    ctx: &AppContext,
    member: Option<&Member>,
) -> Result<PassbackState, sqlx::Error> {
    let has_open_session = match member {
        Some(member) => transaction::has_open_session(&ctx.pool, member.member_id).await?,
        None => false,
    };
    Ok(PassbackState {
        out_gate_active: gate::has_active_out_gate(&ctx.pool).await?,
        has_open_session,
    })
}

async fn record_scan(
    ctx: &AppContext,
    gate: &Gate,
    card_id: String,
    member: Option<&Member>,
    decision: Result<(), DenyReason>,
    scanned_at: &str,
) -> Result<i64, sqlx::Error> {
    let log = NewAccessLog {
        gate_id: gate.gate_id,
        card_id: Some(card_id),
        member_id: member.map(|member| member.member_id),
        user_id: None,
        source: AccessSource::Scan,
        result: if decision.is_ok() {
            AccessResult::Granted
        } else {
            AccessResult::Denied
        },
        reason: decision.err(),
        scanned_at: scanned_at.to_owned(),
    };
    let mut tx = ctx.pool.begin().await?;
    let log_id = access_log::insert(&mut *tx, &log).await?;
    if let (Ok(()), Some(member)) = (decision, member) {
        let passage = Passage {
            member_id: member.member_id,
            gate_id: gate.gate_id,
            gate_type: gate.gate_type,
            log_id,
            time: scanned_at,
        };
        transaction::record_passage(&mut tx, passage).await?;
    }
    tx.commit().await?;
    Ok(log_id)
}

async fn apply_gate_status(
    ctx: &AppContext,
    gate: &Gate,
    log: &AccessLog,
    status: GateStatus,
    now: &str,
) -> Result<(), sqlx::Error> {
    let passed_at = (status == GateStatus::Passed).then_some(now);
    let mut tx = ctx.pool.begin().await?;
    access_log::update_gate_status(&mut *tx, log.log_id, status, passed_at).await?;
    if let Some(member_id) = log.member_id {
        match status {
            GateStatus::Passed => {
                let passage = Passage {
                    member_id,
                    gate_id: gate.gate_id,
                    gate_type: gate.gate_type,
                    log_id: log.log_id,
                    time: now,
                };
                transaction::record_passage(&mut tx, passage).await?;
            }
            GateStatus::Timeout => {
                transaction::cancel_passage(&mut tx, gate.gate_type, log.log_id).await?;
            }
            GateStatus::Pending | GateStatus::Opened => {}
        }
    }
    tx.commit().await
}

fn gate_event(kind: EventKind) -> Option<GateEvent> {
    match kind {
        EventKind::Opened => Some(GateEvent::Opened),
        EventKind::Passed => Some(GateEvent::Passed),
        EventKind::Timeout | EventKind::Ignored => Some(GateEvent::Timeout),
        EventKind::EnrollTimeout | EventKind::EnrollBusy => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::test_support::{TestApp, test_app};
    use crate::models::user;
    use crate::services::mqtt_message::{Action, Outgoing};

    const DEVICE: &str = "ESP-01";
    const GATE_IN: &str = "GATE-IN-01";

    fn scan(card_id: &str, seq: u32) -> ScanMessage {
        ScanMessage {
            gate_sn: GATE_IN.into(),
            card_id: card_id.into(),
            seq,
        }
    }

    fn event(kind: EventKind, req_id: i64) -> EventMessage {
        EventMessage {
            gate_sn: GATE_IN.into(),
            event: kind,
            req_id: Some(req_id),
        }
    }

    async fn scan_card(app: &mut TestApp, card_id: &str, seq: u32) -> Outgoing {
        handle_scan(&app.ctx, DEVICE, scan(card_id, seq))
            .await
            .expect("handle scan");
        app.next_command().expect("command sent")
    }

    async fn send_event(app: &TestApp, kind: EventKind, req_id: i64) {
        handle_event(&app.ctx, DEVICE, event(kind, req_id))
            .await
            .expect("handle event");
    }

    async fn log_status(app: &TestApp, log_id: i64) -> Option<GateStatus> {
        access_log::find_by_id(&app.ctx.pool, log_id)
            .await
            .expect("query log")
            .expect("log exists")
            .gate_status
    }

    async fn has_session(app: &TestApp, member_id: i64) -> bool {
        transaction::has_open_session(&app.ctx.pool, member_id)
            .await
            .expect("query session")
    }

    #[tokio::test]
    async fn grants_registered_member() {
        let mut app = test_app().await;
        let member_id = app.add_member("A1B2C3D4").await;

        let sent = scan_card(&mut app, "a1b2c3d4", 1532).await;

        assert_eq!(sent.device_sn, DEVICE);
        assert_eq!(sent.command.action, Action::Open);
        assert_eq!(sent.command.seq, Some(1532));
        let log_id = sent.command.req_id.expect("req_id set");
        assert_eq!(log_status(&app, log_id).await, Some(GateStatus::Pending));
        assert!(has_session(&app, member_id).await);
        assert_eq!(app.drain_events(), vec![AppEvent::LogsChanged]);
    }

    #[tokio::test]
    async fn denies_unregistered_card() {
        let mut app = test_app().await;

        let sent = scan_card(&mut app, "FFFFFFFF", 9).await;

        assert_eq!(sent.command.action, Action::Deny);
        assert_eq!(sent.command.reason, Some("NOT_REGISTERED"));
        assert_eq!(
            log_status(&app, sent.command.req_id.expect("req_id")).await,
            None
        );
    }

    #[tokio::test]
    async fn ignores_unknown_gate() {
        let mut app = test_app().await;
        let message = ScanMessage {
            gate_sn: "GATE-X".into(),
            ..scan("A1B2C3D4", 1)
        };
        handle_scan(&app.ctx, DEVICE, message)
            .await
            .expect("handle scan");
        assert_eq!(app.next_command(), None);
    }

    #[tokio::test]
    async fn ignores_inactive_gate() {
        let mut app = test_app().await;
        let message = ScanMessage {
            gate_sn: "GATE-OUT-01".into(),
            ..scan("A1B2C3D4", 1)
        };
        handle_scan(&app.ctx, DEVICE, message)
            .await
            .expect("handle scan");
        assert_eq!(app.next_command(), None);
    }

    #[tokio::test]
    async fn ignores_gate_from_other_device() {
        let mut app = test_app().await;
        handle_scan(&app.ctx, "ESP-99", scan("A1B2C3D4", 1))
            .await
            .expect("handle scan");
        assert_eq!(app.next_command(), None);
    }

    #[tokio::test]
    async fn passed_marks_log() {
        let mut app = test_app().await;
        let member_id = app.add_member("A1B2C3D4").await;
        let log_id = scan_card(&mut app, "A1B2C3D4", 1)
            .await
            .command
            .req_id
            .expect("req_id");

        send_event(&app, EventKind::Opened, log_id).await;
        send_event(&app, EventKind::Passed, log_id).await;

        assert_eq!(log_status(&app, log_id).await, Some(GateStatus::Passed));
        assert!(has_session(&app, member_id).await);
    }

    #[tokio::test]
    async fn timeout_cancels_session() {
        let mut app = test_app().await;
        let member_id = app.add_member("A1B2C3D4").await;
        let log_id = scan_card(&mut app, "A1B2C3D4", 1)
            .await
            .command
            .req_id
            .expect("req_id");

        send_event(&app, EventKind::Timeout, log_id).await;

        assert_eq!(log_status(&app, log_id).await, Some(GateStatus::Timeout));
        assert!(!has_session(&app, member_id).await);
    }

    #[tokio::test]
    async fn ignored_is_treated_as_timeout() {
        let mut app = test_app().await;
        app.add_member("A1B2C3D4").await;
        let log_id = scan_card(&mut app, "A1B2C3D4", 1)
            .await
            .command
            .req_id
            .expect("req_id");

        send_event(&app, EventKind::Ignored, log_id).await;

        assert_eq!(log_status(&app, log_id).await, Some(GateStatus::Timeout));
    }

    #[tokio::test]
    async fn late_passed_restores_session() {
        let mut app = test_app().await;
        let member_id = app.add_member("A1B2C3D4").await;
        let log_id = scan_card(&mut app, "A1B2C3D4", 1)
            .await
            .command
            .req_id
            .expect("req_id");

        send_event(&app, EventKind::Timeout, log_id).await;
        send_event(&app, EventKind::Passed, log_id).await;

        assert_eq!(log_status(&app, log_id).await, Some(GateStatus::Passed));
        assert!(has_session(&app, member_id).await);
    }

    #[tokio::test]
    async fn manual_open_uses_seq_zero() {
        let mut app = test_app().await;

        let user_id = user::insert(
            &app.ctx.pool,
            "operator",
            "rahasia",
            "2026-01-01T00:00:00+07:00",
        )
        .await
        .expect("insert user");

        let log_id = open_manually(&app.ctx, 1, user_id)
            .await
            .expect("open manually");

        let sent = app.next_command().expect("command sent");
        assert_eq!(sent.command, Command::open(GATE_IN, 0, log_id));
        assert_eq!(log_status(&app, log_id).await, Some(GateStatus::Pending));
    }

    #[tokio::test]
    async fn manual_open_rejects_inactive_gate() {
        let app = test_app().await;
        let result = open_manually(&app.ctx, 2, 1).await;
        assert!(matches!(result, Err(ControllerError::GateUnavailable)));
    }

    #[tokio::test]
    async fn status_reports_device_state() {
        let mut app = test_app().await;
        let message = StatusMessage {
            state: DeviceState::Offline,
            fw: None,
            ip: None,
            uptime: None,
            rssi: None,
            heap: None,
            gates: Vec::new(),
        };
        handle_status(&app.ctx, DEVICE.into(), message);
        let events = app.drain_events();
        assert!(matches!(
            events.as_slice(),
            [AppEvent::DeviceStatus(status)] if !status.online && status.device_sn == DEVICE
        ));
    }
}
