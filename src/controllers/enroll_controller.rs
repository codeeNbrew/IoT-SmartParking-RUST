use crate::models::card_id::normalize_card_id;
use crate::models::gate;
use crate::models::member::{self, EnrollRejection};
use crate::models::setting;
use crate::services::mqtt_message::{Command, EnrollMessage, EventKind, EventMessage};

use super::{AppContext, AppEvent, ControllerError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrollSession {
    gate_sn: String,
    device_sn: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnrollUpdate {
    Waiting {
        gate_name: String,
        timeout_secs: u32,
    },
    CardRead(String),
    Rejected(EnrollRejection),
    TimedOut,
    Busy,
    Cancelled,
}

pub async fn start(ctx: &AppContext, gate_id: i64) -> Result<(), ControllerError> {
    let gate = gate::find_by_id(&ctx.pool, gate_id)
        .await?
        .filter(|gate| gate.is_active)
        .ok_or(ControllerError::GateUnavailable)?;
    let timeout_secs = setting::enroll_timeout_secs(&ctx.pool).await?;
    ctx.send(
        &gate.device_sn,
        Command::enroll_start(&gate.gate_sn, timeout_secs),
    )?;
    *ctx.enroll_session() = Some(EnrollSession {
        gate_sn: gate.gate_sn,
        device_sn: gate.device_sn,
    });
    ctx.notify(AppEvent::Enroll(EnrollUpdate::Waiting {
        gate_name: gate.gate_name,
        timeout_secs,
    }));
    Ok(())
}

pub fn cancel(ctx: &AppContext) -> Result<(), ControllerError> {
    let Some(session) = ctx.enroll_session().take() else {
        return Ok(());
    };
    ctx.send(&session.device_sn, Command::enroll_cancel(&session.gate_sn))?;
    ctx.notify(AppEvent::Enroll(EnrollUpdate::Cancelled));
    Ok(())
}

pub async fn handle_card(
    ctx: &AppContext,
    device_sn: &str,
    message: EnrollMessage,
) -> Result<(), ControllerError> {
    let Some(session) = take_session(ctx, device_sn, &message.gate_sn) else {
        return Ok(());
    };
    let (command, update) = match check_card(ctx, &message.card_id).await? {
        Ok(card_id) => (
            Command::enroll_ok(&session.gate_sn),
            EnrollUpdate::CardRead(card_id),
        ),
        Err(rejection) => (
            Command::enroll_fail(&session.gate_sn, rejection.as_str()),
            EnrollUpdate::Rejected(rejection),
        ),
    };
    ctx.send(&session.device_sn, command)?;
    ctx.notify(AppEvent::Enroll(update));
    Ok(())
}

pub fn handle_event(ctx: &AppContext, device_sn: &str, message: &EventMessage) {
    if take_session(ctx, device_sn, &message.gate_sn).is_none() {
        return;
    }
    let update = match message.event {
        EventKind::EnrollBusy => EnrollUpdate::Busy,
        _ => EnrollUpdate::TimedOut,
    };
    ctx.notify(AppEvent::Enroll(update));
}

fn take_session(ctx: &AppContext, device_sn: &str, gate_sn: &str) -> Option<EnrollSession> {
    ctx.enroll_session()
        .take_if(|session| session.device_sn == device_sn && session.gate_sn == gate_sn)
}

async fn check_card(
    ctx: &AppContext,
    raw_card_id: &str,
) -> Result<Result<String, EnrollRejection>, sqlx::Error> {
    let Some(card_id) = normalize_card_id(raw_card_id) else {
        return Ok(Err(EnrollRejection::InvalidCard));
    };
    let registered = member::find_by_card_id(&ctx.pool, &card_id)
        .await?
        .is_some();
    Ok(if registered {
        Err(EnrollRejection::AlreadyRegistered)
    } else {
        Ok(card_id)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::test_support::{TestApp, test_app};

    const DEVICE: &str = "ESP-01";
    const GATE_IN: &str = "GATE-IN-01";

    fn card(card_id: &str) -> EnrollMessage {
        EnrollMessage {
            gate_sn: GATE_IN.into(),
            card_id: card_id.into(),
        }
    }

    fn enroll_event(kind: EventKind) -> EventMessage {
        EventMessage {
            gate_sn: GATE_IN.into(),
            event: kind,
            req_id: None,
        }
    }

    async fn started_app() -> TestApp {
        let mut app = test_app().await;
        start(&app.ctx, 1).await.expect("start enroll");
        app.next_command().expect("enroll_start sent");
        app.drain_events();
        app
    }

    async fn read_card(app: &mut TestApp, card_id: &str) {
        handle_card(&app.ctx, DEVICE, card(card_id))
            .await
            .expect("handle card");
    }

    #[tokio::test]
    async fn start_sends_timeout_from_settings() {
        let mut app = test_app().await;
        start(&app.ctx, 1).await.expect("start enroll");
        let sent = app.next_command().expect("command sent");
        assert_eq!(sent.command, Command::enroll_start(GATE_IN, 30));
    }

    #[tokio::test]
    async fn accepts_new_card() {
        let mut app = started_app().await;
        read_card(&mut app, "a1b2c3d4").await;
        assert_eq!(
            app.next_command().map(|o| o.command),
            Some(Command::enroll_ok(GATE_IN))
        );
        assert_eq!(
            app.drain_events(),
            vec![AppEvent::Enroll(EnrollUpdate::CardRead("A1B2C3D4".into()))]
        );
    }

    #[tokio::test]
    async fn rejects_registered_card() {
        let mut app = started_app().await;
        app.add_member("A1B2C3D4").await;
        read_card(&mut app, "A1B2C3D4").await;
        assert_eq!(
            app.next_command().map(|o| o.command),
            Some(Command::enroll_fail(GATE_IN, "ALREADY_REGISTERED"))
        );
    }

    #[tokio::test]
    async fn rejects_invalid_card() {
        let mut app = started_app().await;
        read_card(&mut app, "XYZ").await;
        assert_eq!(
            app.next_command().map(|o| o.command),
            Some(Command::enroll_fail(GATE_IN, "INVALID_CARD"))
        );
    }

    #[tokio::test]
    async fn ignores_card_without_session() {
        let mut app = test_app().await;
        read_card(&mut app, "A1B2C3D4").await;
        assert_eq!(app.next_command(), None);
    }

    #[tokio::test]
    async fn session_ends_after_one_card() {
        let mut app = started_app().await;
        read_card(&mut app, "A1B2C3D4").await;
        app.next_command();
        read_card(&mut app, "B1B2C3D4").await;
        assert_eq!(app.next_command(), None);
    }

    #[tokio::test]
    async fn busy_event_closes_session() {
        let mut app = started_app().await;
        handle_event(&app.ctx, DEVICE, &enroll_event(EventKind::EnrollBusy));
        assert_eq!(
            app.drain_events(),
            vec![AppEvent::Enroll(EnrollUpdate::Busy)]
        );
        read_card(&mut app, "A1B2C3D4").await;
        assert_eq!(app.next_command(), None);
    }

    #[tokio::test]
    async fn cancel_sends_enroll_cancel() {
        let mut app = started_app().await;
        cancel(&app.ctx).expect("cancel enroll");
        assert_eq!(
            app.next_command().map(|o| o.command),
            Some(Command::enroll_cancel(GATE_IN))
        );
        assert_eq!(
            app.drain_events(),
            vec![AppEvent::Enroll(EnrollUpdate::Cancelled)]
        );
    }
}
