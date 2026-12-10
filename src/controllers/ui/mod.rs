mod auth;
mod format;
mod member;
mod monitor;
mod settings;
mod transaction;

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use slint::{ComponentHandle, ModelRc, SharedString, StandardListViewItem, VecModel, Weak};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use crate::MainWindow;
use crate::models::gate::Gate;

use super::gate_controller::DeviceStatus;
use super::{AppContext, AppEvent};

#[derive(Default)]
struct Session {
    user_id: Option<i64>,
    member_ids: Vec<i64>,
    selected_member: Option<i64>,
    member_keyword: String,
    transaction_keyword: String,
    gates: Vec<Gate>,
    selected_gate: Option<i64>,
    devices: BTreeMap<String, DeviceStatus>,
}

#[derive(Clone)]
struct Ui {
    window: Weak<MainWindow>,
    ctx: Arc<AppContext>,
    runtime: Handle,
    session: Arc<Mutex<Session>>,
}

impl Ui {
    fn session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn spawn<T, F, A>(&self, task: F, apply: A)
    where
        T: Send + 'static,
        F: Future<Output = T> + Send + 'static,
        A: FnOnce(&MainWindow, T) + Send + 'static,
    {
        let window = self.window.clone();
        self.runtime.spawn(async move {
            let value = task.await;
            let _ = window.upgrade_in_event_loop(move |window| apply(&window, value));
        });
    }

    fn update<A>(&self, apply: A)
    where
        A: FnOnce(&MainWindow) + Send + 'static,
    {
        let _ = self
            .window
            .upgrade_in_event_loop(move |window| apply(&window));
    }

    fn active_gate(&self, index: i32) -> Option<Gate> {
        let index = usize::try_from(index).ok()?;
        self.session()
            .gates
            .iter()
            .filter(|gate| gate.is_active)
            .nth(index)
            .cloned()
    }
}

pub fn bind(
    window: &MainWindow,
    ctx: Arc<AppContext>,
    runtime: Handle,
    events: mpsc::UnboundedReceiver<AppEvent>,
    broker: String,
) {
    let ui = Ui {
        window: window.as_weak(),
        ctx,
        runtime,
        session: Arc::default(),
    };
    auth::bind(&ui, window);
    monitor::bind(&ui, window, broker);
    member::bind(&ui, window);
    transaction::bind(&ui, window);
    settings::bind(&ui, window);
    listen(ui, events);
}

fn listen(ui: Ui, mut events: mpsc::UnboundedReceiver<AppEvent>) {
    let runtime = ui.runtime.clone();
    runtime.spawn(async move {
        while let Some(event) = events.recv().await {
            handle_event(&ui, event);
        }
    });
}

fn handle_event(ui: &Ui, event: AppEvent) {
    match event {
        AppEvent::BrokerConnected(connected) => monitor::show_broker(ui, connected),
        AppEvent::LogsChanged => {
            monitor::refresh_logs(ui);
            transaction::refresh(ui);
        }
        AppEvent::DeviceStatus(status) => monitor::update_device(ui, status),
        AppEvent::Enroll(update) => member::show_enroll(ui, update),
    }
}

fn load_all(ui: &Ui) {
    monitor::refresh_logs(ui);
    settings::refresh_gates(ui);
    settings::load(ui);
    member::refresh(ui);
    member::new_member(ui);
    transaction::refresh(ui);
}

fn table(rows: Vec<Vec<String>>) -> ModelRc<ModelRc<StandardListViewItem>> {
    let rows: Vec<ModelRc<StandardListViewItem>> = rows
        .into_iter()
        .map(|cells| {
            let items: Vec<StandardListViewItem> =
                cells.iter().map(|cell| cell.as_str().into()).collect();
            ModelRc::new(VecModel::from(items))
        })
        .collect();
    ModelRc::new(VecModel::from(rows))
}

fn strings(items: Vec<String>) -> ModelRc<SharedString> {
    let items: Vec<SharedString> = items.into_iter().map(SharedString::from).collect();
    ModelRc::new(VecModel::from(items))
}
