pub mod auth_controller;
pub mod dashboard_controller;
pub mod enroll_controller;
pub mod gate_controller;
pub mod member_controller;
pub mod settings_controller;
pub mod transaction_controller;
pub mod ui;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, FixedOffset};
use sqlx::SqlitePool;
use tokio::sync::mpsc;

use crate::models::gate::GateInputError;
use crate::models::member::MemberInputError;
use crate::models::setting::SettingsError;
use crate::models::user::{PasswordError, UserError};
use crate::models::{setting, timestamp};
use crate::services::mqtt::MqttSignal;
use crate::services::mqtt_message::{Command, Incoming, Outgoing};

use enroll_controller::{EnrollSession, EnrollUpdate};
use gate_controller::DeviceStatus;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEvent {
    BrokerConnected(bool),
    LogsChanged,
    DeviceStatus(DeviceStatus),
    Enroll(EnrollUpdate),
}

#[derive(Debug, thiserror::Error)]
pub enum ControllerError {
    #[error("Kesalahan database: {0}")]
    Database(#[from] sqlx::Error),
    #[error("{0}")]
    User(#[from] UserError),
    #[error("{0}")]
    MemberInput(#[from] MemberInputError),
    #[error("{0}")]
    GateInput(#[from] GateInputError),
    #[error("{0}")]
    Settings(#[from] SettingsError),
    #[error("{0}")]
    Password(#[from] PasswordError),
    #[error("Username atau password salah")]
    InvalidLogin,
    #[error("Gate tidak ditemukan atau nonaktif")]
    GateUnavailable,
    #[error("Koneksi MQTT tidak tersedia")]
    OutboxClosed,
}

pub struct AppContext {
    pub pool: SqlitePool,
    outbox: mpsc::UnboundedSender<Outgoing>,
    events: mpsc::UnboundedSender<AppEvent>,
    enroll: Mutex<Option<EnrollSession>>,
}

impl AppContext {
    pub fn new(
        pool: SqlitePool,
        outbox: mpsc::UnboundedSender<Outgoing>,
        events: mpsc::UnboundedSender<AppEvent>,
    ) -> Self {
        Self {
            pool,
            outbox,
            events,
            enroll: Mutex::new(None),
        }
    }

    fn send(&self, device_sn: &str, command: Command) -> Result<(), ControllerError> {
        let outgoing = Outgoing {
            device_sn: device_sn.to_owned(),
            command,
        };
        self.outbox
            .send(outgoing)
            .map_err(|_| ControllerError::OutboxClosed)
    }

    fn notify(&self, event: AppEvent) {
        let _ = self.events.send(event);
    }

    fn enroll_session(&self) -> MutexGuard<'_, Option<EnrollSession>> {
        self.enroll.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub async fn current_time(pool: &SqlitePool) -> Result<DateTime<FixedOffset>, sqlx::Error> {
    Ok(timestamp::now(setting::timezone_offset(pool).await?))
}

pub async fn run_dispatcher(ctx: Arc<AppContext>, mut signals: mpsc::Receiver<MqttSignal>) {
    while let Some(signal) = signals.recv().await {
        let message = match signal {
            MqttSignal::Connected => {
                ctx.notify(AppEvent::BrokerConnected(true));
                continue;
            }
            MqttSignal::Disconnected => {
                ctx.notify(AppEvent::BrokerConnected(false));
                continue;
            }
            MqttSignal::Message(message) => message,
        };
        if let Err(error) = dispatch(&ctx, message).await {
            eprintln!("failed to handle mqtt message: {error}");
        }
    }
}

async fn dispatch(ctx: &AppContext, incoming: Incoming) -> Result<(), ControllerError> {
    match incoming {
        Incoming::Scan(device_sn, message) => {
            gate_controller::handle_scan(ctx, &device_sn, message).await
        }
        Incoming::Event(device_sn, message) if message.event.is_enroll() => {
            enroll_controller::handle_event(ctx, &device_sn, &message);
            Ok(())
        }
        Incoming::Event(device_sn, message) => {
            gate_controller::handle_event(ctx, &device_sn, message).await
        }
        Incoming::Enroll(device_sn, message) => {
            enroll_controller::handle_card(ctx, &device_sn, message).await
        }
        Incoming::Status(device_sn, message) => {
            gate_controller::handle_status(ctx, device_sn, message);
            Ok(())
        }
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    use crate::models::member::MemberInput;
    use crate::models::test_support::memory_pool;

    pub struct TestApp {
        pub ctx: AppContext,
        pub outbox: mpsc::UnboundedReceiver<Outgoing>,
        pub events: mpsc::UnboundedReceiver<AppEvent>,
    }

    impl TestApp {
        pub fn next_command(&mut self) -> Option<Outgoing> {
            self.outbox.try_recv().ok()
        }

        pub fn drain_events(&mut self) -> Vec<AppEvent> {
            std::iter::from_fn(|| self.events.try_recv().ok()).collect()
        }

        pub async fn add_member(&self, card_id: &str) -> i64 {
            let input = MemberInput {
                card_id: card_id.into(),
                name: "Budi".into(),
                is_active: true,
                anti_passback: true,
                active_date: "2020-01-01".into(),
                ..MemberInput::default()
            };
            member_controller::save(&self.ctx, None, input)
                .await
                .expect("save member")
        }
    }

    pub async fn test_app() -> TestApp {
        let (outbox_tx, outbox) = mpsc::unbounded_channel();
        let (events_tx, events) = mpsc::unbounded_channel();
        TestApp {
            ctx: AppContext::new(memory_pool().await, outbox_tx, events_tx),
            outbox,
            events,
        }
    }
}
