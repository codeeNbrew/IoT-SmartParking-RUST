#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod controllers;
mod models;
mod services;

use std::error::Error;
use std::sync::Arc;

use tokio::sync::mpsc;

use controllers::{AppContext, AppEvent};
use models::{setting, timestamp, user};
use services::{database, mqtt};

slint::include_modules!();

struct Backend {
    ctx: Arc<AppContext>,
    events: mpsc::UnboundedReceiver<AppEvent>,
    broker: String,
}

fn main() -> Result<(), Box<dyn Error>> {
    let runtime = tokio::runtime::Runtime::new()?;
    let backend = runtime.block_on(start_backend())?;
    let window = MainWindow::new()?;
    let _clock = controllers::ui::bind(
        &window,
        backend.ctx,
        runtime.handle().clone(),
        backend.events,
        backend.broker,
    );
    window.run()?;
    Ok(())
}

async fn start_backend() -> Result<Backend, Box<dyn Error>> {
    let pool = database::open(&database::default_path()).await?;
    let now = timestamp::format(controllers::current_time(&pool).await?);
    user::ensure_default_admin(&pool, &now).await?;

    let port = setting::mqtt_port(&pool).await?;
    let (host, broker) = match setting::mqtt_host(&pool).await? {
        Some(host) => {
            let broker = format!("{host}:{port}");
            (host, broker)
        }
        None => {
            mqtt::start_broker(port);
            (mqtt::LOCALHOST.to_owned(), format!("Internal, port {port}"))
        }
    };
    let (publisher, incoming) = mqtt::connect(&host, port);

    let (outbox_tx, outbox_rx) = mpsc::unbounded_channel();
    let (events_tx, events) = mpsc::unbounded_channel();
    mqtt::spawn_sender(publisher, outbox_rx);

    let ctx = Arc::new(AppContext::new(pool, outbox_tx, events_tx));
    tokio::spawn(controllers::run_dispatcher(Arc::clone(&ctx), incoming));
    Ok(Backend {
        ctx,
        events,
        broker,
    })
}
