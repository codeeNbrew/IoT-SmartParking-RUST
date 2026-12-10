#include <WiFi.h>
#include <SPI.h>
#include <MFRC522.h>
#include <PubSubClient.h>
#include <ESP32Servo.h>
#include <ArduinoJson.h>
#include <Preferences.h>

#define FW_VERSION "1.0.0"

#define PIN_SCK 18
#define PIN_MISO 19
#define PIN_MOSI 23
#define PIN_BUZZER 21
#define PIN_STATUS_LED 22

#define MAX_GATES 2

struct GatePins {
  uint8_t ss;
  uint8_t rst;
  uint8_t servo;
  uint8_t trig;
  uint8_t echo;
  uint8_t lampRed;
  uint8_t lampGreen;
};

const GatePins GATE_PINS[MAX_GATES] = {
  {5, 4, 25, 27, 34, 13, 14},
  {17, 16, 26, 32, 35, 33, 15},
};

const uint8_t SERVO_CLOSED_ANGLE = 0;
const uint8_t SERVO_OPEN_ANGLE = 90;

const uint16_t KEEPALIVE_S = 10;
const uint32_t CMD_TIMEOUT_MS = 3000;
const uint32_t OPEN_TIMEOUT_MS = 15000;
const uint32_t ENROLL_TIMEOUT_DEFAULT_S = 30;
const uint32_t DEBOUNCE_MS = 3000;
const uint32_t RECONNECT_MS = 5000;
const uint32_t HEALTH_MS = 60000;
const uint32_t VEHICLE_CLEAR_MS = 1500;
const uint32_t SERVO_MOVE_MS = 800;
const uint32_t ULTRASONIC_INTERVAL_MS = 60;
const uint32_t READER_POLL_MS = 50;
const uint8_t VEHICLE_CONFIRM_COUNT = 3;
const uint8_t REOPEN_CONFIRM_COUNT = 2;
const uint16_t MQTT_BUFFER = 512;
const uint16_t MQTT_SOCKET_TIMEOUT_S = 10;

struct Config {
  String wifiSsid;
  String wifiPass;
  String mqttHost;
  uint16_t mqttPort;
  String mqttUser;
  String mqttPass;
  String deviceSn;
  String gateSn[MAX_GATES];
  bool gateEnabled[MAX_GATES];
  uint16_t gateDistCm[MAX_GATES];
};

enum GateState { ST_IDLE, ST_WAITING, ST_OPEN, ST_VEHICLE, ST_CLOSING, ST_ENROLL };
const char* STATE_NAMES[] = {"IDLE", "WAITING", "OPEN", "VEHICLE", "CLOSING", "ENROLL"};

struct Gate {
  bool enabled;
  String sn;
  uint16_t distCm;
  GateState state;
  uint32_t stateSince;
  uint32_t pendingSeq;
  long reqId;
  String lastCard;
  uint32_t lastCardAt;
  uint32_t lastPollAt;
  uint32_t enrollTimeoutMs;
  uint8_t nearCount;
  bool clearing;
  uint32_t clearSince;
};

struct Buzzer {
  uint8_t remaining;
  uint16_t onMs;
  uint16_t offMs;
  bool on;
  uint32_t at;
};

Config cfg;
Preferences prefs;
WiFiClient wifiClient;
PubSubClient mqtt(wifiClient);

MFRC522 readers[MAX_GATES] = {
  MFRC522(GATE_PINS[0].ss, GATE_PINS[0].rst),
  MFRC522(GATE_PINS[1].ss, GATE_PINS[1].rst),
};
Servo servos[MAX_GATES];
Gate gates[MAX_GATES];
Buzzer buzzer = {0, 0, 0, false, 0};

String topicScan;
String topicEnroll;
String topicEvent;
String topicStatus;
String topicCmd;
String mqttClientId;

uint32_t seqCounter = 0;
uint32_t lastReconnectAt = 0;
bool reconnectAttempted = false;
uint32_t lastHealthAt = 0;
uint32_t lastUltrasonicAt = 0;
uint8_t ultrasonicTurn = 0;
String serialLine;

void loadConfig() {
  prefs.begin("parkir", true);
  cfg.wifiSsid = prefs.getString("wifi_ssid", "");
  cfg.wifiPass = prefs.getString("wifi_pass", "");
  cfg.mqttHost = prefs.getString("mqtt_host", "192.168.1.10");
  cfg.mqttPort = prefs.getUShort("mqtt_port", 1883);
  cfg.mqttUser = prefs.getString("mqtt_user", "");
  cfg.mqttPass = prefs.getString("mqtt_pass", "");
  cfg.deviceSn = prefs.getString("device_sn", "ESP-01");
  cfg.gateSn[0] = prefs.getString("gate1_sn", "GATE-IN-01");
  cfg.gateSn[1] = prefs.getString("gate2_sn", "GATE-OUT-01");
  cfg.gateEnabled[0] = prefs.getBool("gate1_enabled", true);
  cfg.gateEnabled[1] = prefs.getBool("gate2_enabled", false);
  cfg.gateDistCm[0] = prefs.getUShort("gate1_dist", 50);
  cfg.gateDistCm[1] = prefs.getUShort("gate2_dist", 50);
  prefs.end();
}

void buildTopics() {
  String base = "sistemparking_kel5/" + cfg.deviceSn;
  topicScan = base + "/scan";
  topicEnroll = base + "/enroll";
  topicEvent = base + "/event";
  topicStatus = base + "/status";
  topicCmd = base + "/cmd";
}

void beep(uint8_t count, uint16_t onMs, uint16_t offMs) {
  if (count == 0) return;
  buzzer = {count, onMs, offMs, true, millis()};
  digitalWrite(PIN_BUZZER, HIGH);
}

void beepRead() { beep(1, 60, 100); }
void beepOpen() { beep(1, 250, 100); }
void beepDeny() { beep(3, 80, 100); }
void beepError() { beep(1, 700, 100); }
void beepEnrollStart() { beep(2, 80, 100); }
void beepEnrollOk() { beep(1, 400, 100); }
void beepEnrollFail() { beep(3, 80, 100); }

void updateBuzzer() {
  if (buzzer.remaining == 0) return;
  uint32_t now = millis();
  if (buzzer.on && now - buzzer.at >= buzzer.onMs) {
    digitalWrite(PIN_BUZZER, LOW);
    buzzer.on = false;
    buzzer.at = now;
    buzzer.remaining--;
  } else if (!buzzer.on && buzzer.remaining > 0 && now - buzzer.at >= buzzer.offMs) {
    digitalWrite(PIN_BUZZER, HIGH);
    buzzer.on = true;
    buzzer.at = now;
  }
}

void updateStatusLed() {
  uint32_t now = millis();
  if (mqtt.connected()) {
    digitalWrite(PIN_STATUS_LED, HIGH);
  } else if (WiFi.status() == WL_CONNECTED) {
    digitalWrite(PIN_STATUS_LED, (now / 1000) % 2);
  } else {
    digitalWrite(PIN_STATUS_LED, (now / 150) % 2);
  }
}

String uidToHex(const MFRC522::Uid& uid) {
  String out;
  for (byte i = 0; i < uid.size; i++) {
    if (uid.uidByte[i] < 0x10) out += "0";
    out += String(uid.uidByte[i], HEX);
  }
  out.toUpperCase();
  return out;
}

int findGate(const char* sn) {
  for (int i = 0; i < MAX_GATES; i++) {
    if (gates[i].enabled && gates[i].sn == sn) return i;
  }
  return -1;
}

void setState(int idx, GateState st) {
  Gate& g = gates[idx];
  g.state = st;
  g.stateSince = millis();
  g.nearCount = 0;
  g.clearing = false;
  Serial.printf("[%s] state -> %s\n", g.sn.c_str(), STATE_NAMES[st]);
}

bool publishJson(const String& topic, JsonDocument& doc, bool retained) {
  if (!mqtt.connected()) return false;
  char buf[MQTT_BUFFER];
  size_t n = serializeJson(doc, buf, sizeof(buf));
  if (n == 0 || n >= sizeof(buf)) return false;
  return mqtt.publish(topic.c_str(), buf, retained);
}

void publishScan(int idx, const String& cardId, uint32_t seq) {
  JsonDocument doc;
  doc["gate_sn"] = gates[idx].sn;
  doc["card_id"] = cardId;
  doc["seq"] = seq;
  publishJson(topicScan, doc, false);
}

void publishEnroll(int idx, const String& cardId) {
  JsonDocument doc;
  doc["gate_sn"] = gates[idx].sn;
  doc["card_id"] = cardId;
  publishJson(topicEnroll, doc, false);
}

void publishEvent(int idx, const char* event, long reqId) {
  JsonDocument doc;
  doc["gate_sn"] = gates[idx].sn;
  doc["event"] = event;
  if (reqId >= 0) doc["req_id"] = reqId;
  publishJson(topicEvent, doc, false);
}

void publishOnline() {
  JsonDocument doc;
  doc["state"] = "online";
  doc["fw"] = FW_VERSION;
  doc["ip"] = WiFi.localIP().toString();
  JsonArray arr = doc["gates"].to<JsonArray>();
  for (int i = 0; i < MAX_GATES; i++) {
    if (gates[i].enabled) arr.add(gates[i].sn);
  }
  publishJson(topicStatus, doc, true);
}

void publishHealth() {
  JsonDocument doc;
  doc["state"] = "online";
  doc["uptime"] = millis() / 1000;
  doc["rssi"] = WiFi.RSSI();
  doc["heap"] = ESP.getFreeHeap();
  JsonArray arr = doc["gates"].to<JsonArray>();
  for (int i = 0; i < MAX_GATES; i++) {
    if (!gates[i].enabled) continue;
    JsonObject o = arr.add<JsonObject>();
    o["gate_sn"] = gates[i].sn;
    o["state"] = STATE_NAMES[gates[i].state];
  }
  publishJson(topicStatus, doc, true);
}

void setLamp(int idx, bool open) {
  const GatePins& p = GATE_PINS[idx];
  digitalWrite(p.lampGreen, open ? HIGH : LOW);
  digitalWrite(p.lampRed, open ? LOW : HIGH);
}

void openServo(int idx) {
  servos[idx].write(SERVO_OPEN_ANGLE);
  setLamp(idx, true);
}

void closeServo(int idx) {
  servos[idx].write(SERVO_CLOSED_ANGLE);
  setLamp(idx, false);
}

void handleOpen(int idx, long seq, long reqId) {
  Gate& g = gates[idx];
  if (reqId < 0 || seq < 0) return;
  bool manual = seq == 0 && g.state == ST_IDLE;
  bool fromScan = seq > 0 && g.state == ST_WAITING && (uint32_t)seq == g.pendingSeq;
  if (!manual && !fromScan) {
    publishEvent(idx, "ignored", reqId);
    return;
  }
  g.reqId = reqId;
  openServo(idx);
  beepOpen();
  setState(idx, ST_OPEN);
  publishEvent(idx, "opened", reqId);
}

void handleDeny(int idx, long seq) {
  Gate& g = gates[idx];
  if (g.state != ST_WAITING || seq <= 0 || (uint32_t)seq != g.pendingSeq) return;
  beepDeny();
  setState(idx, ST_IDLE);
}

void handleEnrollStart(int idx, long timeoutS) {
  Gate& g = gates[idx];
  if (g.state != ST_IDLE) {
    publishEvent(idx, "enroll_busy", -1);
    return;
  }
  if (timeoutS <= 0) timeoutS = ENROLL_TIMEOUT_DEFAULT_S;
  g.enrollTimeoutMs = (uint32_t)timeoutS * 1000UL;
  beepEnrollStart();
  setState(idx, ST_ENROLL);
}

void handleEnrollCancel(int idx) {
  if (gates[idx].state == ST_ENROLL) setState(idx, ST_IDLE);
}

void onMqttMessage(char* topic, byte* payload, unsigned int length) {
  JsonDocument doc;
  if (deserializeJson(doc, payload, length)) {
    Serial.println("[mqtt] json tidak valid");
    return;
  }
  const char* gateSn = doc["gate_sn"] | "";
  const char* action = doc["action"] | "";
  int idx = findGate(gateSn);
  if (idx < 0 || action[0] == '\0') return;

  long seq = doc["seq"] | -1L;
  long reqId = doc["req_id"] | -1L;

  if (strcmp(action, "open") == 0) {
    handleOpen(idx, seq, reqId);
  } else if (strcmp(action, "deny") == 0) {
    handleDeny(idx, seq);
  } else if (strcmp(action, "enroll_start") == 0) {
    handleEnrollStart(idx, doc["timeout"] | (long)ENROLL_TIMEOUT_DEFAULT_S);
  } else if (strcmp(action, "enroll_cancel") == 0) {
    handleEnrollCancel(idx);
  } else if (strcmp(action, "enroll_ok") == 0) {
    beepEnrollOk();
  } else if (strcmp(action, "enroll_fail") == 0) {
    beepEnrollFail();
  }
}

void ensureMqtt() {
  if (WiFi.status() != WL_CONNECTED || mqtt.connected()) return;
  uint32_t now = millis();
  if (reconnectAttempted && now - lastReconnectAt < RECONNECT_MS) return;
  reconnectAttempted = true;
  lastReconnectAt = now;

  const char* user = cfg.mqttUser.length() ? cfg.mqttUser.c_str() : nullptr;
  const char* pass = cfg.mqttPass.length() ? cfg.mqttPass.c_str() : nullptr;
  Serial.printf("[mqtt] connect %s:%u\n", cfg.mqttHost.c_str(), cfg.mqttPort);
  bool ok = mqtt.connect(mqttClientId.c_str(), user, pass,
                         topicStatus.c_str(), 0, true, "{\"state\":\"offline\"}");
  if (!ok) {
    Serial.printf("[mqtt] gagal, rc=%d, client %s\n", mqtt.state(), mqttClientId.c_str());
    return;
  }
  Serial.println("[mqtt] terhubung");
  mqtt.subscribe(topicCmd.c_str(), 1);
  publishOnline();
  lastHealthAt = now;
}

void pollReader(int idx) {
  Gate& g = gates[idx];
  if (g.state != ST_IDLE && g.state != ST_ENROLL) return;
  uint32_t now = millis();
  if (now - g.lastPollAt < READER_POLL_MS) return;
  g.lastPollAt = now;

  MFRC522& r = readers[idx];
  if (!r.PICC_IsNewCardPresent() || !r.PICC_ReadCardSerial()) return;
  String cardId = uidToHex(r.uid);
  r.PICC_HaltA();
  r.PCD_StopCrypto1();

  if (cardId == g.lastCard && now - g.lastCardAt < DEBOUNCE_MS) return;
  g.lastCard = cardId;
  g.lastCardAt = now;
  Serial.printf("[%s] kartu %s\n", g.sn.c_str(), cardId.c_str());

  if (!mqtt.connected()) {
    beepError();
    if (g.state == ST_ENROLL) setState(idx, ST_IDLE);
    return;
  }

  if (g.state == ST_ENROLL) {
    publishEnroll(idx, cardId);
    beepRead();
    setState(idx, ST_IDLE);
    return;
  }

  g.pendingSeq = ++seqCounter;
  publishScan(idx, cardId, g.pendingSeq);
  beepRead();
  setState(idx, ST_WAITING);
}

bool needsUltrasonic(const Gate& g) {
  return g.enabled && (g.state == ST_OPEN || g.state == ST_VEHICLE || g.state == ST_CLOSING);
}

long readDistanceCm(int idx) {
  const GatePins& p = GATE_PINS[idx];
  digitalWrite(p.trig, LOW);
  delayMicroseconds(2);
  digitalWrite(p.trig, HIGH);
  delayMicroseconds(10);
  digitalWrite(p.trig, LOW);
  unsigned long duration = pulseIn(p.echo, HIGH, 25000UL);
  if (duration == 0) return -1;
  return (long)(duration / 58UL);
}

void onDistance(int idx, long cm) {
  Gate& g = gates[idx];
  bool isNear = cm > 0 && cm < g.distCm;

  switch (g.state) {
    case ST_OPEN:
      if (isNear) {
        if (++g.nearCount >= VEHICLE_CONFIRM_COUNT) setState(idx, ST_VEHICLE);
      } else {
        g.nearCount = 0;
      }
      break;

    case ST_VEHICLE:
      if (isNear) {
        g.clearing = false;
      } else if (!g.clearing) {
        g.clearing = true;
        g.clearSince = millis();
      }
      break;

    case ST_CLOSING:
      if (isNear) {
        if (++g.nearCount >= REOPEN_CONFIRM_COUNT) {
          openServo(idx);
          setState(idx, ST_VEHICLE);
        }
      } else {
        g.nearCount = 0;
      }
      break;

    default:
      break;
  }
}

void updateUltrasonic() {
  uint32_t now = millis();
  if (now - lastUltrasonicAt < ULTRASONIC_INTERVAL_MS) return;
  for (int n = 0; n < MAX_GATES; n++) {
    int idx = (ultrasonicTurn + n) % MAX_GATES;
    if (!needsUltrasonic(gates[idx])) continue;
    onDistance(idx, readDistanceCm(idx));
    ultrasonicTurn = (idx + 1) % MAX_GATES;
    lastUltrasonicAt = millis();
    return;
  }
}

void updateGate(int idx) {
  Gate& g = gates[idx];
  uint32_t now = millis();
  uint32_t elapsed = now - g.stateSince;

  switch (g.state) {
    case ST_WAITING:
      if (elapsed >= CMD_TIMEOUT_MS) {
        beepError();
        setState(idx, ST_IDLE);
      }
      break;

    case ST_OPEN:
      if (elapsed >= OPEN_TIMEOUT_MS) {
        closeServo(idx);
        publishEvent(idx, "timeout", g.reqId);
        setState(idx, ST_CLOSING);
      }
      break;

    case ST_VEHICLE:
      if (g.clearing && now - g.clearSince >= VEHICLE_CLEAR_MS) {
        closeServo(idx);
        publishEvent(idx, "passed", g.reqId);
        setState(idx, ST_CLOSING);
      }
      break;

    case ST_CLOSING:
      if (elapsed >= SERVO_MOVE_MS) {
        g.reqId = -1;
        setState(idx, ST_IDLE);
      }
      break;

    case ST_ENROLL:
      if (elapsed >= g.enrollTimeoutMs) {
        publishEvent(idx, "enroll_timeout", -1);
        setState(idx, ST_IDLE);
      }
      break;

    default:
      break;
  }
}

void printConfig() {
  Serial.println("---- config ----");
  Serial.printf("fw            : %s\n", FW_VERSION);
  Serial.printf("wifi_ssid     : %s\n", cfg.wifiSsid.c_str());
  Serial.printf("wifi_pass     : %s\n", cfg.wifiPass.length() ? "****" : "");
  Serial.printf("mqtt_host     : %s\n", cfg.mqttHost.c_str());
  Serial.printf("mqtt_port     : %u\n", cfg.mqttPort);
  Serial.printf("mqtt_user     : %s\n", cfg.mqttUser.c_str());
  Serial.printf("mqtt_pass     : %s\n", cfg.mqttPass.length() ? "****" : "");
  Serial.printf("device_sn     : %s\n", cfg.deviceSn.c_str());
  for (int i = 0; i < MAX_GATES; i++) {
    Serial.printf("gate%d_sn      : %s\n", i + 1, cfg.gateSn[i].c_str());
    Serial.printf("gate%d_enabled : %d\n", i + 1, cfg.gateEnabled[i]);
    Serial.printf("gate%d_dist    : %u\n", i + 1, cfg.gateDistCm[i]);
  }
  Serial.printf("wifi          : %s\n", WiFi.status() == WL_CONNECTED ? WiFi.localIP().toString().c_str() : "disconnected");
  Serial.printf("mqtt          : %s\n", mqtt.connected() ? "connected" : "disconnected");
  Serial.println("----------------");
}

void printHelp() {
  Serial.println("show");
  Serial.println("set <key> <value>");
  Serial.println("  key: wifi_ssid wifi_pass mqtt_host mqtt_port mqtt_user mqtt_pass device_sn");
  Serial.println("       gate1_sn gate2_sn gate1_enabled gate2_enabled gate1_dist gate2_dist");
  Serial.println("reboot");
  Serial.println("factory_reset");
}

bool setConfig(const String& key, const String& value) {
  static const char* STRING_KEYS[] = {"wifi_ssid", "wifi_pass", "mqtt_host", "mqtt_user",
                                      "mqtt_pass", "device_sn", "gate1_sn", "gate2_sn"};
  static const char* USHORT_KEYS[] = {"mqtt_port", "gate1_dist", "gate2_dist"};
  static const char* BOOL_KEYS[] = {"gate1_enabled", "gate2_enabled"};

  prefs.begin("parkir", false);
  bool ok = false;
  for (const char* k : STRING_KEYS) {
    if (key == k) { prefs.putString(k, value); ok = true; }
  }
  for (const char* k : USHORT_KEYS) {
    if (key == k && value.toInt() > 0) { prefs.putUShort(k, (uint16_t)value.toInt()); ok = true; }
  }
  for (const char* k : BOOL_KEYS) {
    if (key == k) { prefs.putBool(k, value == "1" || value == "true"); ok = true; }
  }
  prefs.end();
  return ok;
}

void handleSerialCommand(String line) {
  line.trim();
  if (line.length() == 0) return;

  if (line == "help") {
    printHelp();
  } else if (line == "show") {
    printConfig();
  } else if (line == "reboot") {
    ESP.restart();
  } else if (line == "factory_reset") {
    prefs.begin("parkir", false);
    prefs.clear();
    prefs.end();
    Serial.println("OK, reboot...");
    delay(200);
    ESP.restart();
  } else if (line.startsWith("set ")) {
    String rest = line.substring(4);
    rest.trim();
    int sp = rest.indexOf(' ');
    String key = sp < 0 ? rest : rest.substring(0, sp);
    String value = sp < 0 ? "" : rest.substring(sp + 1);
    value.trim();
    if (setConfig(key, value)) {
      Serial.println("OK, ketik 'reboot' untuk menerapkan");
    } else {
      Serial.println("ERROR: key atau value tidak valid");
    }
  } else {
    Serial.println("ERROR: perintah tidak dikenal, ketik 'help'");
  }
}

void readSerial() {
  while (Serial.available()) {
    char c = (char)Serial.read();
    if (c == '\n' || c == '\r') {
      if (serialLine.length()) handleSerialCommand(serialLine);
      serialLine = "";
    } else if (serialLine.length() < 128) {
      serialLine += c;
    }
  }
}

String buildClientId() {
  uint64_t mac = ESP.getEfuseMac();
  char suffix[7];
  snprintf(suffix, sizeof(suffix), "%06llX", (unsigned long long)((mac >> 24) & 0xFFFFFF));
  return "sistemparking_kel5-" + cfg.deviceSn + "-" + suffix;
}

void setupGates() {
  SPI.begin(PIN_SCK, PIN_MISO, PIN_MOSI);
  for (int i = 0; i < MAX_GATES; i++) {
    const GatePins& p = GATE_PINS[i];
    Gate& g = gates[i];
    g.enabled = cfg.gateEnabled[i];
    g.sn = cfg.gateSn[i];
    g.distCm = cfg.gateDistCm[i];
    g.state = ST_IDLE;
    g.stateSince = millis();
    g.pendingSeq = 0;
    g.reqId = -1;
    g.lastCardAt = 0;
    g.lastPollAt = 0;
    g.enrollTimeoutMs = ENROLL_TIMEOUT_DEFAULT_S * 1000UL;
    g.nearCount = 0;
    g.clearing = false;
    g.clearSince = 0;

    pinMode(p.ss, OUTPUT);
    digitalWrite(p.ss, HIGH);
    if (!g.enabled) continue;

    readers[i].PCD_Init();
    Serial.printf("[%s] ", g.sn.c_str());
    readers[i].PCD_DumpVersionToSerial();

    pinMode(p.lampRed, OUTPUT);
    pinMode(p.lampGreen, OUTPUT);

    pinMode(p.trig, OUTPUT);
    digitalWrite(p.trig, LOW);
    pinMode(p.echo, INPUT);

    servos[i].setPeriodHertz(50);
    servos[i].attach(p.servo, 500, 2400);
    closeServo(i);
  }
}

void setup() {
  Serial.begin(115200);
  delay(200);
  pinMode(PIN_BUZZER, OUTPUT);
  digitalWrite(PIN_BUZZER, LOW);
  pinMode(PIN_STATUS_LED, OUTPUT);
  digitalWrite(PIN_STATUS_LED, LOW);

  loadConfig();
  buildTopics();
  setupGates();

  WiFi.mode(WIFI_STA);
  WiFi.setHostname(cfg.deviceSn.c_str());
  WiFi.setAutoReconnect(true);
  if (cfg.wifiSsid.length()) {
    WiFi.begin(cfg.wifiSsid.c_str(), cfg.wifiPass.c_str());
  } else {
    Serial.println("wifi_ssid kosong, atur lewat: set wifi_ssid <nama>");
  }

  mqtt.setServer(cfg.mqttHost.c_str(), cfg.mqttPort);
  mqtt.setCallback(onMqttMessage);
  mqtt.setBufferSize(MQTT_BUFFER);
  mqtt.setKeepAlive(KEEPALIVE_S);
  mqtt.setSocketTimeout(MQTT_SOCKET_TIMEOUT_S);
  mqttClientId = buildClientId();

  printConfig();
  printHelp();
}

void loop() {
  readSerial();
  ensureMqtt();
  mqtt.loop();

  for (int i = 0; i < MAX_GATES; i++) {
    if (!gates[i].enabled) continue;
    pollReader(i);
    updateGate(i);
  }
  updateUltrasonic();

  if (mqtt.connected() && millis() - lastHealthAt >= HEALTH_MS) {
    lastHealthAt = millis();
    publishHealth();
  }

  updateBuzzer();
  updateStatusLed();
}