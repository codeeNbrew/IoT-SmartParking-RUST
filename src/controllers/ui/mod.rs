mod auth;
mod dashboard;
mod format;
mod member;
mod settings;
mod transaction;

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use chrono::FixedOffset;
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use crate::models::access_log::GateActivity;
use crate::models::gate::Gate;
use crate::models::timestamp;
use crate::{AppState, MainWindow};

use super::gate_controller::DeviceStatus;
use super::{AppContext, AppEvent};

const CLOCK_TICK: Duration = Duration::from_secs(1);
const PAGE_DASHBOARD: i32 = 0;
const PAGE_MEMBER: i32 = 1;
const PAGE_TRANSACTION: i32 = 2;

#[derive(Default)]
struct Session {
    user_id: Option<i64>,
    offset: Option<FixedOffset>,
    member_ids: Vec<i64>,
    selected_member: Option<i64>,
    member_keyword: String,
    gates: Vec<Gate>,
    selected_gate: Option<i64>,
    devices: BTreeMap<String, DeviceStatus>,
    gate_activity: Vec<(Gate, Option<GateActivity>)>,
    scan_member: Option<i64>,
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
) -> Timer {
    let ui = Ui {
        window: window.as_weak(),
        ctx,
        runtime,
        session: Arc::default(),
    };
    let app = window.global::<AppState>();
    app.set_broker(broker.into());
    {
        let ui = ui.clone();
        app.on_page_changed(move |page| show_page(&ui, page));
    }
    auth::bind(&ui, window);
    dashboard::bind(&ui, window);
    member::bind(&ui, window);
    transaction::bind(&ui, window);
    settings::bind(&ui, window);
    settings::load(&ui);
    let clock = start_clock(&ui);
    listen(ui, events);
    clock
}

fn start_clock(ui: &Ui) -> Timer {
    let timer = Timer::default();
    let ui = ui.clone();
    timer.start(TimerMode::Repeated, CLOCK_TICK, move || tick(&ui));
    timer
}

fn tick(ui: &Ui) {
    let Some(offset) = ui.session().offset else {
        return;
    };
    let Some(window) = ui.window.upgrade() else {
        return;
    };
    let line = format::clock_line(timestamp::now(offset));
    let app = window.global::<AppState>();
    if app.get_clock() != line.as_str() {
        app.set_clock(line.into());
    }
}

fn show_page(ui: &Ui, page: i32) {
    match page {
        PAGE_DASHBOARD => dashboard::refresh(ui),
        PAGE_MEMBER => member::refresh(ui),
        PAGE_TRANSACTION => transaction::refresh(ui),
        _ => {}
    }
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
        AppEvent::BrokerConnected(connected) => ui.update(move |window| {
            window.global::<AppState>().set_broker_connected(connected);
        }),
        AppEvent::LogsChanged => {
            dashboard::refresh(ui);
            transaction::refresh(ui);
        }
        AppEvent::DeviceStatus(status) => dashboard::update_device(ui, status),
        AppEvent::Enroll(update) => member::show_enroll(ui, update),
    }
}

fn load_all(ui: &Ui) {
    settings::load(ui);
    settings::refresh_gates(ui);
    dashboard::refresh(ui);
    member::refresh(ui);
    member::new_member(ui);
    transaction::reset(ui);
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

fn strings(items: Vec<String>) -> ModelRc<SharedString> {
    model(items.into_iter().map(SharedString::from).collect())
}
