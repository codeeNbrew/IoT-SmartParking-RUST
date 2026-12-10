use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rumqttc::{AsyncClient, Event, EventLoop, MqttOptions, Packet, QoS};
use rumqttd::{Broker, Config, ConnectionSettings, RouterConfig, ServerSettings};
use tokio::sync::mpsc;

use super::mqtt_message::{
    Command, Incoming, Outgoing, SUBSCRIPTIONS, command_topic, parse_incoming,
};

pub const LOCALHOST: &str = "127.0.0.1";
const CLIENT_ID_PREFIX: &str = "sistemparking_kel5-app";
const KEEP_ALIVE: Duration = Duration::from_secs(10);
const RECONNECT_DELAY: Duration = Duration::from_secs(3);
const CHANNEL_CAPACITY: usize = 64;

#[derive(Debug, thiserror::Error)]
pub enum MqttError {
    #[error("cannot encode command: {0}")]
    Encode(#[from] serde_json::Error),
    #[error("cannot publish command: {0}")]
    Publish(#[from] rumqttc::ClientError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MqttSignal {
    Connected,
    Disconnected,
    Message(Incoming),
}

#[derive(Clone)]
pub struct MqttPublisher {
    client: AsyncClient,
}

impl MqttPublisher {
    pub async fn send(&self, device_sn: &str, command: &Command) -> Result<(), MqttError> {
        let payload = serde_json::to_vec(command)?;
        self.client
            .publish(command_topic(device_sn), QoS::AtLeastOnce, false, payload)
            .await?;
        Ok(())
    }
}

pub fn spawn_sender(publisher: MqttPublisher, mut outbox: mpsc::UnboundedReceiver<Outgoing>) {
    tokio::spawn(async move {
        while let Some(outgoing) = outbox.recv().await {
            if let Err(error) = publisher.send(&outgoing.device_sn, &outgoing.command).await {
                eprintln!("mqtt send to {} failed: {error}", outgoing.device_sn);
            }
        }
    });
}

pub fn start_broker(port: u16) -> JoinHandle<()> {
    let mut broker = Broker::new(broker_config(port));
    thread::spawn(move || {
        if let Err(error) = broker.start() {
            eprintln!("mqtt broker stopped: {error}");
        }
    })
}

pub fn connect(host: &str, port: u16) -> (MqttPublisher, mpsc::Receiver<MqttSignal>) {
    let mut options = MqttOptions::new(client_id(), host, port);
    options.set_keep_alive(KEEP_ALIVE);
    let (client, event_loop) = AsyncClient::new(options, CHANNEL_CAPACITY);
    let (sender, receiver) = mpsc::channel(CHANNEL_CAPACITY);
    tokio::spawn(run_event_loop(client.clone(), event_loop, sender));
    (MqttPublisher { client }, receiver)
}

fn client_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.subsec_nanos())
        .unwrap_or_default();
    format!("{CLIENT_ID_PREFIX}-{:x}{nanos:x}", std::process::id())
}

async fn run_event_loop(
    client: AsyncClient,
    mut event_loop: EventLoop,
    sender: mpsc::Sender<MqttSignal>,
) {
    let mut connected = false;
    loop {
        let signal = match event_loop.poll().await {
            Ok(Event::Incoming(Packet::ConnAck(_))) => {
                connected = true;
                subscribe_all(&client).await;
                Some(MqttSignal::Connected)
            }
            Ok(Event::Incoming(Packet::Publish(publish))) => {
                parse_incoming(&publish.topic, &publish.payload).map(MqttSignal::Message)
            }
            Ok(_) => None,
            Err(error) => {
                eprintln!("mqtt connection error: {error}");
                tokio::time::sleep(RECONNECT_DELAY).await;
                std::mem::take(&mut connected).then_some(MqttSignal::Disconnected)
            }
        };
        if let Some(signal) = signal
            && sender.send(signal).await.is_err()
        {
            return;
        }
    }
}

async fn subscribe_all(client: &AsyncClient) {
    for topic in SUBSCRIPTIONS {
        if let Err(error) = client.subscribe(topic, QoS::AtMostOnce).await {
            eprintln!("mqtt subscribe {topic} failed: {error}");
        }
    }
}

fn broker_config(port: u16) -> Config {
    let server = ServerSettings {
        name: "v4".into(),
        listen: SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)),
        tls: None,
        next_connection_delay_ms: 1,
        connections: ConnectionSettings {
            connection_timeout_ms: 60_000,
            max_payload_size: 20_480,
            max_inflight_count: 100,
            auth: None,
            external_auth: None,
            dynamic_filters: true,
        },
    };
    Config {
        router: RouterConfig {
            max_connections: 100,
            max_outgoing_packet_count: 200,
            max_segment_size: 10 * 1024 * 1024,
            max_segment_count: 10,
            ..RouterConfig::default()
        },
        v4: Some(HashMap::from([("1".to_owned(), server)])),
        ..Config::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::mqtt_message::ScanMessage;

    const TEST_PORT: u16 = 18_830;

    #[tokio::test(flavor = "multi_thread")]
    async fn receives_scan_through_embedded_broker() {
        start_broker(TEST_PORT);
        let (_publisher, mut receiver) = connect(LOCALHOST, TEST_PORT);

        let mut options = MqttOptions::new("fake-esp32", LOCALHOST, TEST_PORT);
        options.set_keep_alive(KEEP_ALIVE);
        let (device, mut device_loop) = AsyncClient::new(options, 10);
        tokio::spawn(async move {
            loop {
                if device_loop.poll().await.is_err() {
                    tokio::time::sleep(RECONNECT_DELAY).await;
                }
            }
        });

        let payload = r#"{"gate_sn":"GATE-IN-01","card_id":"A1B2C3D4","seq":7}"#;
        let received = tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                device
                    .publish(
                        "sistemparking_kel5/ESP-01/scan",
                        QoS::AtMostOnce,
                        false,
                        payload,
                    )
                    .await
                    .expect("publish scan");
                tokio::select! {
                    Some(MqttSignal::Message(message)) = receiver.recv() => break message,
                    _ = tokio::time::sleep(Duration::from_millis(300)) => {}
                }
            }
        })
        .await
        .expect("scan received in time");

        let expected = ScanMessage {
            gate_sn: "GATE-IN-01".into(),
            card_id: "A1B2C3D4".into(),
            seq: 7,
        };
        assert_eq!(received, Incoming::Scan("ESP-01".into(), expected));
    }
}
