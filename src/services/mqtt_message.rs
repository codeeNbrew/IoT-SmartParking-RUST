use serde::{Deserialize, Serialize};

pub const TOPIC_PREFIX: &str = "sistemparking_kel5";
pub const SUBSCRIPTIONS: [&str; 4] = [
    "sistemparking_kel5/+/scan",
    "sistemparking_kel5/+/enroll",
    "sistemparking_kel5/+/event",
    "sistemparking_kel5/+/status",
];

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ScanMessage {
    pub gate_sn: String,
    pub card_id: String,
    pub seq: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct EnrollMessage {
    pub gate_sn: String,
    pub card_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Opened,
    Passed,
    Timeout,
    Ignored,
    EnrollTimeout,
    EnrollBusy,
}

impl EventKind {
    pub fn is_enroll(self) -> bool {
        matches!(self, Self::EnrollTimeout | Self::EnrollBusy)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct EventMessage {
    pub gate_sn: String,
    pub event: EventKind,
    pub req_id: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceState {
    Online,
    Offline,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum GateReport {
    Serial(String),
    Detail { gate_sn: String, state: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct StatusMessage {
    pub state: DeviceState,
    pub fw: Option<String>,
    pub ip: Option<String>,
    pub uptime: Option<u64>,
    pub rssi: Option<i32>,
    pub heap: Option<u64>,
    #[serde(default)]
    pub gates: Vec<GateReport>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    Scan(String, ScanMessage),
    Enroll(String, EnrollMessage),
    Event(String, EventMessage),
    Status(String, StatusMessage),
}

pub fn parse_incoming(topic: &str, payload: &[u8]) -> Option<Incoming> {
    let (device_sn, kind) = split_topic(topic)?;
    let device_sn = device_sn.to_owned();
    match kind {
        "scan" => parse::<ScanMessage>(payload)
            .filter(|m| has_text(&m.gate_sn) && has_text(&m.card_id))
            .map(|m| Incoming::Scan(device_sn, m)),
        "enroll" => parse::<EnrollMessage>(payload)
            .filter(|m| has_text(&m.gate_sn) && has_text(&m.card_id))
            .map(|m| Incoming::Enroll(device_sn, m)),
        "event" => parse::<EventMessage>(payload)
            .filter(|m| has_text(&m.gate_sn) && (m.event.is_enroll() || m.req_id.is_some()))
            .map(|m| Incoming::Event(device_sn, m)),
        "status" => parse::<StatusMessage>(payload).map(|m| Incoming::Status(device_sn, m)),
        _ => None,
    }
}

fn split_topic(topic: &str) -> Option<(&str, &str)> {
    let mut parts = topic.split('/');
    let prefix = parts.next()?;
    let device_sn = parts.next()?;
    let kind = parts.next()?;
    let valid = prefix == TOPIC_PREFIX && has_text(device_sn) && parts.next().is_none();
    valid.then_some((device_sn, kind))
}

fn parse<T: for<'de> Deserialize<'de>>(payload: &[u8]) -> Option<T> {
    serde_json::from_slice(payload).ok()
}

fn has_text(value: &str) -> bool {
    !value.trim().is_empty()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Open,
    Deny,
    EnrollStart,
    EnrollCancel,
    EnrollOk,
    EnrollFail,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Command {
    pub gate_sn: String,
    pub action: Action,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seq: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub req_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u32>,
}

impl Command {
    fn new(gate_sn: &str, action: Action) -> Self {
        Self {
            gate_sn: gate_sn.to_owned(),
            action,
            seq: None,
            req_id: None,
            reason: None,
            timeout: None,
        }
    }

    pub fn open(gate_sn: &str, seq: u32, req_id: i64) -> Self {
        Self {
            seq: Some(seq),
            req_id: Some(req_id),
            ..Self::new(gate_sn, Action::Open)
        }
    }

    pub fn deny(gate_sn: &str, seq: u32, req_id: i64, reason: &'static str) -> Self {
        Self {
            seq: Some(seq),
            req_id: Some(req_id),
            reason: Some(reason),
            ..Self::new(gate_sn, Action::Deny)
        }
    }

    pub fn enroll_start(gate_sn: &str, timeout: u32) -> Self {
        Self {
            timeout: Some(timeout),
            ..Self::new(gate_sn, Action::EnrollStart)
        }
    }

    pub fn enroll_cancel(gate_sn: &str) -> Self {
        Self::new(gate_sn, Action::EnrollCancel)
    }

    pub fn enroll_ok(gate_sn: &str) -> Self {
        Self::new(gate_sn, Action::EnrollOk)
    }

    pub fn enroll_fail(gate_sn: &str, reason: &'static str) -> Self {
        Self {
            reason: Some(reason),
            ..Self::new(gate_sn, Action::EnrollFail)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outgoing {
    pub device_sn: String,
    pub command: Command,
}

pub fn command_topic(device_sn: &str) -> String {
    format!("{TOPIC_PREFIX}/{device_sn}/cmd")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(command: &Command) -> String {
        serde_json::to_string(command).expect("serialize command")
    }

    #[test]
    fn parses_scan() {
        let payload = br#"{"gate_sn":"GATE-IN-01","card_id":"A1B2C3D4","seq":1532}"#;
        let expected = ScanMessage {
            gate_sn: "GATE-IN-01".into(),
            card_id: "A1B2C3D4".into(),
            seq: 1532,
        };
        assert_eq!(
            parse_incoming("sistemparking_kel5/ESP-01/scan", payload),
            Some(Incoming::Scan("ESP-01".into(), expected))
        );
    }

    #[test]
    fn ignores_invalid_json() {
        assert_eq!(
            parse_incoming("sistemparking_kel5/ESP-01/scan", b"{not json"),
            None
        );
    }

    #[test]
    fn ignores_empty_required_field() {
        let payload = br#"{"gate_sn":"","card_id":"A1B2C3D4","seq":1}"#;
        assert_eq!(
            parse_incoming("sistemparking_kel5/ESP-01/scan", payload),
            None
        );
    }

    #[test]
    fn ignores_unknown_topic() {
        let payload = br#"{"gate_sn":"GATE-IN-01","card_id":"A1B2C3D4","seq":1}"#;
        assert_eq!(
            parse_incoming("sistemparking_kel5/ESP-01/other", payload),
            None
        );
        assert_eq!(parse_incoming("lain/ESP-01/scan", payload), None);
        assert_eq!(
            parse_incoming("sistemparking_kel5/ESP-01/scan/x", payload),
            None
        );
    }

    #[test]
    fn parses_gate_event() {
        let payload = br#"{"gate_sn":"GATE-IN-01","event":"passed","req_id":17}"#;
        let Some(Incoming::Event(_, message)) =
            parse_incoming("sistemparking_kel5/ESP-01/event", payload)
        else {
            panic!("expected event");
        };
        assert_eq!(message.event, EventKind::Passed);
        assert_eq!(message.req_id, Some(17));
    }

    #[test]
    fn ignores_gate_event_without_req_id() {
        let payload = br#"{"gate_sn":"GATE-IN-01","event":"timeout"}"#;
        assert_eq!(
            parse_incoming("sistemparking_kel5/ESP-01/event", payload),
            None
        );
    }

    #[test]
    fn parses_enroll_event_without_req_id() {
        let payload = br#"{"gate_sn":"GATE-IN-01","event":"enroll_busy"}"#;
        assert!(parse_incoming("sistemparking_kel5/ESP-01/event", payload).is_some());
    }

    #[test]
    fn parses_online_status_with_gate_list() {
        let payload =
            br#"{"state":"online","fw":"1.0.0","ip":"192.168.1.50","gates":["GATE-IN-01"]}"#;
        let Some(Incoming::Status(_, status)) =
            parse_incoming("sistemparking_kel5/ESP-01/status", payload)
        else {
            panic!("expected status");
        };
        assert_eq!(status.state, DeviceState::Online);
        assert_eq!(status.gates, vec![GateReport::Serial("GATE-IN-01".into())]);
    }

    #[test]
    fn parses_health_status() {
        let payload = br#"{"state":"online","uptime":3600,"rssi":-58,"heap":182340,"gates":[{"gate_sn":"GATE-IN-01","state":"IDLE"}]}"#;
        let Some(Incoming::Status(_, status)) =
            parse_incoming("sistemparking_kel5/ESP-01/status", payload)
        else {
            panic!("expected status");
        };
        assert_eq!(status.rssi, Some(-58));
        assert_eq!(
            status.gates,
            vec![GateReport::Detail {
                gate_sn: "GATE-IN-01".into(),
                state: "IDLE".into()
            }]
        );
    }

    #[test]
    fn parses_offline_last_will() {
        let Some(Incoming::Status(_, status)) = parse_incoming(
            "sistemparking_kel5/ESP-01/status",
            br#"{"state":"offline"}"#,
        ) else {
            panic!("expected status");
        };
        assert_eq!(status.state, DeviceState::Offline);
    }

    #[test]
    fn serializes_commands_like_contract() {
        let cases = [
            (
                Command::open("GATE-IN-01", 1532, 17),
                r#"{"gate_sn":"GATE-IN-01","action":"open","seq":1532,"req_id":17}"#,
            ),
            (
                Command::open("GATE-IN-01", 0, 19),
                r#"{"gate_sn":"GATE-IN-01","action":"open","seq":0,"req_id":19}"#,
            ),
            (
                Command::deny("GATE-IN-01", 1533, 18, "EXPIRED"),
                r#"{"gate_sn":"GATE-IN-01","action":"deny","seq":1533,"req_id":18,"reason":"EXPIRED"}"#,
            ),
            (
                Command::enroll_start("GATE-IN-01", 30),
                r#"{"gate_sn":"GATE-IN-01","action":"enroll_start","timeout":30}"#,
            ),
            (
                Command::enroll_cancel("GATE-IN-01"),
                r#"{"gate_sn":"GATE-IN-01","action":"enroll_cancel"}"#,
            ),
            (
                Command::enroll_ok("GATE-IN-01"),
                r#"{"gate_sn":"GATE-IN-01","action":"enroll_ok"}"#,
            ),
            (
                Command::enroll_fail("GATE-IN-01", "ALREADY_REGISTERED"),
                r#"{"gate_sn":"GATE-IN-01","action":"enroll_fail","reason":"ALREADY_REGISTERED"}"#,
            ),
        ];
        for (command, expected) in cases {
            assert_eq!(json(&command), expected);
        }
    }

    #[test]
    fn builds_command_topic() {
        assert_eq!(command_topic("ESP-01"), "sistemparking_kel5/ESP-01/cmd");
    }
}
