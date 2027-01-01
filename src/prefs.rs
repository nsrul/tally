//! Settings. The first launch reads the Swift app's defaults domain. After that the JSON file is the copy this app writes.

use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::process::Command;

const DOMAIN: &str = "com.nnayz.tally";

fn file() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join("Library/Application Support/Tally/settings.json")
}

pub fn load() -> Map<String, Value> {
    if let Ok(bytes) = std::fs::read(file()) {
        if let Ok(Value::Object(map)) = serde_json::from_slice(&bytes) {
            return map;
        }
    }
    export_defaults().unwrap_or_default()
}

pub fn save(map: &Map<String, Value>) {
    if let Some(parent) = file().parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&Value::Object(map.clone())) {
        let _ = std::fs::write(file(), bytes);
    }
    import_defaults(map);
}

fn export_defaults() -> Option<Map<String, Value>> {
    let exported = Command::new("defaults").args(["export", DOMAIN, "-"]).output().ok()?;
    if !exported.status.success() || exported.stdout.is_empty() {
        return None;
    }
    let mut child = Command::new("plutil").args(["-convert", "json", "-o", "-", "-"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        let _ = stdin.write_all(&exported.stdout);
    }
    let output = child.wait_with_output().ok()?;
    if !output.status.success() {
        return None;
    }
    match serde_json::from_slice(&output.stdout) {
        Ok(Value::Object(map)) => Some(normalize(map)),
        _ => None,
    }
}

fn normalize(mut map: Map<String, Value>) -> Map<String, Value> {
    if let Some(value) = map.remove("modelCaps") {
        map.insert("modelCaps".into(), caps_value(value));
    }
    if let Some(value) = map.get("snoozedUntil").cloned() {
        if let Some(ts) = date_value(&value) {
            map.insert("snoozedUntil".into(), json!(ts));
        }
    }
    map
}

fn caps_value(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(map),
        Value::String(text) => {
            if let Ok(Value::Object(map)) = serde_json::from_str(&text) {
                return Value::Object(map);
            }
            if let Ok(bytes) = base64_decode(&text) {
                if let Ok(Value::Object(map)) = serde_json::from_slice(&bytes) {
                    return Value::Object(map);
                }
            }
            json!({})
        }
        _ => json!({}),
    }
}

fn date_value(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64().or_else(|| number.as_f64().map(|n| n as i64)),
        Value::String(text) => crate::clock::parse_iso(text).or_else(|| text.parse().ok()),
        _ => None,
    }
}

fn import_defaults(map: &Map<String, Value>) {
    let Ok(bytes) = serde_json::to_vec(map) else { return };
    let path = std::env::temp_dir().join(format!("tally-defaults-{}.json", std::process::id()));
    if std::fs::write(&path, bytes).is_err() {
        return;
    }
    let plist = std::env::temp_dir().join(format!("tally-defaults-{}.plist", std::process::id()));
    let converted = Command::new("plutil").args(["-convert", "xml1", "-o"]).arg(&plist).arg(&path).status();
    if converted.map(|s| s.success()).unwrap_or(false) {
        let _ = Command::new("defaults").args(["import", DOMAIN]).arg(&plist).status();
    }
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&plist);
}

fn base64_decode(text: &str) -> Result<Vec<u8>, ()> {
    let padded = {
        let mut t = text.trim().to_string();
        while t.len() % 4 != 0 {
            t.push('=');
        }
        t
    };
    let bytes = padded.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 4 <= bytes.len() {
        let vals = [
            digit(bytes[i])?,
            digit(bytes[i + 1])?,
            if bytes[i + 2] == b'=' { 0 } else { digit(bytes[i + 2])? },
            if bytes[i + 3] == b'=' { 0 } else { digit(bytes[i + 3])? },
        ];
        let n = (vals[0] << 18) | (vals[1] << 12) | (vals[2] << 6) | vals[3];
        out.push((n >> 16) as u8);
        if bytes[i + 2] != b'=' {
            out.push((n >> 8) as u8);
        }
        if bytes[i + 3] != b'=' {
            out.push(n as u8);
        }
        i += 4;
    }
    Ok(out)
}

fn digit(byte: u8) -> Result<u32, ()> {
    match byte {
        b'A'..=b'Z' => Ok((byte - b'A') as u32),
        b'a'..=b'z' => Ok((byte - b'a' + 26) as u32),
        b'0'..=b'9' => Ok((byte - b'0' + 52) as u32),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(()),
    }
}

pub fn string<'a>(map: &'a Map<String, Value>, key: &str) -> &'a str {
    map.get(key).and_then(Value::as_str).unwrap_or("")
}

pub fn bool_key(map: &Map<String, Value>, key: &str, default: bool) -> bool {
    match map.get(key) {
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0) != 0,
        Some(Value::String(text)) => text == "1" || text.eq_ignore_ascii_case("true"),
        _ => default,
    }
}

pub fn number(map: &Map<String, Value>, key: &str, default: f64) -> f64 {
    match map.get(key) {
        Some(Value::Number(number)) => number.as_f64().unwrap_or(default),
        Some(Value::String(text)) => text.parse().unwrap_or(default),
        _ => default,
    }
}

pub fn strings(map: &Map<String, Value>, key: &str) -> Option<Vec<String>> {
    map.get(key).and_then(Value::as_array).map(|list| list.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
}

pub fn caps(map: &Map<String, Value>) -> std::collections::BTreeMap<String, f64> {
    let mut out = std::collections::BTreeMap::new();
    let Some(Value::Object(object)) = map.get("modelCaps") else { return out };
    for (key, value) in object {
        if let Some(amount) = value.as_f64().or_else(|| value.as_str().and_then(|t| t.parse().ok())) {
            out.insert(key.clone(), amount);
        }
    }
    out
}


