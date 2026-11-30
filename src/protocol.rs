//! Paquets du protocole KDE Connect (JSON, un paquet par ligne).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const PROTOCOL_VERSION: i64 = 8;
pub const UDP_PORT: u16 = 1716;
pub const TCP_PORT_MIN: u16 = 1716;
pub const TCP_PORT_MAX: u16 = 1764;

/// Ce que le PC accepte de recevoir.
pub const INCOMING: &[&str] = &[
    "kdeconnect.ping",
    "kdeconnect.battery",
    "kdeconnect.notification",
    "kdeconnect.sms.messages",
    "kdeconnect.telephony",
    "kdeconnect.clipboard",
    "kdeconnect.clipboard.connect",
    "phonelink.screen.status",
    "phonelink.contacts",
    "phonelink.update.status",
    "phonelink.log",
];

/// Ce que le PC peut envoyer.
pub const OUTGOING: &[&str] = &[
    "kdeconnect.ping",
    "kdeconnect.notification.request",
    "kdeconnect.notification.reply",
    "kdeconnect.notification.action",
    "kdeconnect.sms.request",
    "kdeconnect.sms.request_conversations",
    "kdeconnect.sms.request_conversation",
    "kdeconnect.telephony.request_mute",
    "kdeconnect.findmyphone.request",
    "kdeconnect.clipboard",
    "kdeconnect.clipboard.connect",
    "phonelink.call",
    "phonelink.screen.start",
    "phonelink.screen.stop",
    "phonelink.input",
    "phonelink.contacts.request",
    "phonelink.update.available",
];

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Packet {
    #[serde(default)]
    pub id: Value,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub body: Value,
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl Packet {
    pub fn new(kind: &str, body: Value) -> Self {
        Self { id: json!(now_ms()), kind: kind.to_string(), body }
    }

    pub fn to_line(&self) -> Vec<u8> {
        let mut v = serde_json::to_vec(self).unwrap_or_default();
        v.push(b'\n');
        v
    }
}

/// Lecture tolerante d'un champ texte (string, nombre ou bool).
pub fn s(v: &Value, key: &str) -> String {
    match &v[key] {
        Value::String(x) => x.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

/// Lecture tolerante d'un entier (nombre ou string).
pub fn i(v: &Value, key: &str) -> i64 {
    match &v[key] {
        Value::Number(n) => n.as_i64().unwrap_or(0),
        Value::String(x) => x.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

pub fn b(v: &Value, key: &str) -> Option<bool> {
    v[key].as_bool()
}

pub fn identity(device_id: &str, device_name: &str, tcp_port: u16) -> Packet {
    Packet::new(
        "kdeconnect.identity",
        json!({
            "deviceId": device_id,
            "deviceName": device_name,
            "deviceType": "desktop",
            "protocolVersion": PROTOCOL_VERSION,
            "incomingCapabilities": INCOMING,
            "outgoingCapabilities": OUTGOING,
            "tcpPort": tcp_port,
        }),
    )
}

pub fn pair(pair: bool) -> Packet {
    Packet::new(
        "kdeconnect.pair",
        json!({ "pair": pair, "timestamp": chrono::Utc::now().timestamp() }),
    )
}

pub fn ping() -> Packet {
    Packet::new("kdeconnect.ping", json!({}))
}

pub fn find_phone() -> Packet {
    Packet::new("kdeconnect.findmyphone.request", json!({}))
}

pub fn notifications_request_all() -> Packet {
    Packet::new("kdeconnect.notification.request", json!({ "request": true }))
}

pub fn notification_dismiss(id: &str) -> Packet {
    Packet::new("kdeconnect.notification.request", json!({ "cancel": id }))
}

pub fn notification_reply(reply_id: &str, message: &str) -> Packet {
    Packet::new(
        "kdeconnect.notification.reply",
        json!({ "requestReplyId": reply_id, "message": message }),
    )
}

pub fn notification_action(key: &str, action: &str) -> Packet {
    Packet::new("kdeconnect.notification.action", json!({ "key": key, "action": action }))
}

pub fn sms_send(number: &str, text: &str) -> Packet {
    Packet::new(
        "kdeconnect.sms.request",
        json!({
            "version": 2,
            "sendSms": true,
            "phoneNumber": number,
            "addresses": [ { "address": number } ],
            "messageBody": text,
        }),
    )
}

pub fn sms_request_conversations() -> Packet {
    Packet::new("kdeconnect.sms.request_conversations", json!({}))
}

pub fn sms_request_conversation(thread_id: i64) -> Packet {
    Packet::new(
        "kdeconnect.sms.request_conversation",
        json!({ "threadID": thread_id, "numberToRequest": 100 }),
    )
}

pub fn mute_ringer() -> Packet {
    Packet::new("kdeconnect.telephony.request_mute", json!({}))
}

// ---- extensions PhoneLink (application compagnon)

/// action : "dial", "answer" ou "hangup".
pub fn call(action: &str, number: &str) -> Packet {
    Packet::new("phonelink.call", json!({ "action": action, "number": number }))
}

pub fn screen_start(port: u16, max_size: u32, bitrate_mbps: u32, fps: u32, audio: bool) -> Packet {
    Packet::new(
        "phonelink.screen.start",
        json!({
            "port": port,
            "maxSize": max_size,
            "bitrate": bitrate_mbps.max(1) * 1_000_000,
            "fps": if fps == 0 { 60 } else { fps },
            "audio": audio,
        }),
    )
}

pub fn screen_stop() -> Packet {
    Packet::new("phonelink.screen.stop", json!({}))
}

pub fn input_tap(x: f32, y: f32, duration_ms: u64) -> Packet {
    Packet::new("phonelink.input", json!({ "action": "tap", "x": x, "y": y, "duration": duration_ms }))
}

pub fn input_swipe(x1: f32, y1: f32, x2: f32, y2: f32, duration_ms: u64) -> Packet {
    Packet::new(
        "phonelink.input",
        json!({ "action": "swipe", "x1": x1, "y1": y1, "x2": x2, "y2": y2, "duration": duration_ms }),
    )
}

/// key : back, home, recents, notifications, lock, backspace, enter.
pub fn input_key(key: &str) -> Packet {
    Packet::new("phonelink.input", json!({ "action": "key", "key": key }))
}

pub fn input_text(text: &str) -> Packet {
    Packet::new("phonelink.input", json!({ "action": "text", "text": text }))
}

pub fn update_available(version: u64, url: &str, sha256: &str, size: u64) -> Packet {
    Packet::new(
        "phonelink.update.available",
        json!({ "version": version, "url": url, "sha256": sha256, "size": size }),
    )
}

pub fn contacts_request() -> Packet {
    Packet::new("phonelink.contacts.request", json!({}))
}

pub fn clipboard(content: &str) -> Packet {
    Packet::new("kdeconnect.clipboard", json!({ "content": content }))
}
