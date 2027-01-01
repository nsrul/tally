//! Codex, Claude, Grok, and Cursor quotas from the sign-in already on this Mac.

use crate::clock;
use serde_json::Value;
use std::ffi::c_void;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Quota {
    pub percent: Option<f64>,
    pub detail: String,
    pub unavailable: bool,
}

impl Quota {
    pub fn ready(percent: f64, detail: impl Into<String>) -> Self {
        Self { percent: Some(percent), detail: detail.into(), unavailable: false }
    }
    pub fn missing(detail: impl Into<String>) -> Self {
        Self { percent: None, detail: detail.into(), unavailable: true }
    }
    pub fn failed(detail: impl Into<String>) -> Self {
        Self { percent: None, detail: detail.into(), unavailable: false }
    }
}

pub fn read_claude() -> Quota {
    let Some(file) = json_file(".claude.json") else { return Quota::missing("Sign in with Claude Code") };
    parse_claude(&file)
}

pub fn codex_request(home: &std::path::Path) -> Result<CodexCall, Quota> {
    let Some(file) = json_at(&home.join(".codex/auth.json")) else { return Err(Quota::missing("Sign in with Codex")) };
    let tokens = file.get("tokens").and_then(Value::as_object);
    let access = tokens.and_then(|t| t.get("access_token")).and_then(Value::as_str).unwrap_or("");
    if access.is_empty() {
        let api_key = file.get("OPENAI_API_KEY").and_then(Value::as_str).unwrap_or("");
        if file.get("auth_mode").and_then(Value::as_str) == Some("apikey") || !api_key.is_empty() {
            return Err(Quota::missing("Codex is using an API key, not a ChatGPT plan"));
        }
        return Err(Quota::missing("Sign in with Codex"));
    }
    let account = tokens.and_then(|t| t.get("account_id")).and_then(Value::as_str).unwrap_or("").to_string();
    Ok(CodexCall { access: access.into(), account })
}

pub struct CodexCall {
    pub access: String,
    pub account: String,
}

pub fn grok_request() -> Result<GrokCall, Quota> {
    let Some((token, expires)) = grok_token() else { return Err(Quota::missing("Sign in with Grok")) };
    if expires < clock_now() {
        return Err(Quota::missing("Open Grok to refresh the session"));
    }
    Ok(GrokCall { token, version: grok_version() })
}

pub struct GrokCall {
    pub token: String,
    pub version: String,
}

pub fn cursor_request() -> Result<CursorCall, Quota> {
    let Some(token) = cursor_token() else { return Err(Quota::missing("Sign in to Cursor")) };
    Ok(CursorCall { token: token.clone(), user: jwt_claim(&token, "sub").and_then(|sub| sub.rsplit('|').next().map(str::to_string)) })
}

pub struct CursorCall {
    pub token: String,
    pub user: Option<String>,
}

pub fn parse_codex(bytes: &[u8]) -> Quota {
    let Ok(root) = serde_json::from_slice::<Value>(bytes) else { return Quota::failed("Codex didn't return a usage window") };
    let Some(rate) = root.get("rate_limit").and_then(Value::as_object) else { return Quota::failed("Codex didn't return a usage window") };
    let Some(primary) = rate.get("primary_window").and_then(Value::as_object) else { return Quota::failed("Codex didn't return a usage window") };
    let Some(used) = json_number(primary.get("used_percent")) else { return Quota::failed("Codex didn't return a usage window") };
    let mut bits = Vec::new();
    if let Some(plan) = root.get("plan_type").and_then(Value::as_str).filter(|p| !p.is_empty()) {
        let mut chars = plan.chars();
        let titled = chars.next().map(|c| c.to_ascii_uppercase().to_string()).unwrap_or_default() + chars.as_str();
        bits.push(titled);
    }
    bits.push(window_name(json_number(primary.get("limit_window_seconds"))));
    if let Some(secondary) = rate.get("secondary_window").and_then(Value::as_object) {
        if let Some(week) = json_number(secondary.get("used_percent")) {
            bits.push(format!("week {}%", week.round() as i64));
        }
    }
    if let Some(reset) = resets(parse_date(primary.get("reset_at"))) {
        bits.push(reset);
    }
    Quota::ready(used, bits.join(" · "))
}

pub fn parse_claude(root: &Value) -> Quota {
    let Some(cache) = root.get("cachedUsageUtilization").and_then(Value::as_object) else { return Quota::missing("Sign in with Claude Code") };
    let Some(util) = cache.get("utilization").and_then(Value::as_object) else { return Quota::missing("Sign in with Claude Code") };
    let session = json_number(util.get("five_hour").and_then(|v| v.get("utilization")));
    let week = json_number(util.get("seven_day").and_then(|v| v.get("utilization")));
    if session.is_none() && week.is_none() {
        return Quota::missing("Sign in with Claude Code");
    }
    let mut bits = Vec::new();
    if let Some(session) = session {
        bits.push(format!("5h {}%", session.round() as i64));
    }
    if let Some(week) = week {
        bits.push(format!("week {}%", week.round() as i64));
    }
    if let Some(ms) = json_number(cache.get("fetchedAtMs")) {
        bits.push(format!("as of {}", clock::clock((ms / 1000.0) as i64, false)));
    }
    Quota::ready(session.unwrap_or(0.0).max(week.unwrap_or(0.0)), bits.join(" · "))
}

pub fn parse_grok(bytes: &[u8]) -> Quota {
    let Ok(root) = serde_json::from_slice::<Value>(bytes) else { return Quota::failed("Couldn't read Grok usage") };
    let config = root.get("config").unwrap_or(&root);
    let Some(used) = json_number(config.get("creditUsagePercent")) else { return Quota::failed("Grok didn't return a usage window") };
    let mut bits = vec!["Week".into()];
    if let Some(end) = config.get("currentPeriod").and_then(|p| p.get("end")) {
        if let Some(reset) = resets(parse_date(Some(end))) {
            bits.push(reset);
        }
    }
    let products: Vec<String> = config.get("productUsage").and_then(Value::as_array).map(|list| {
        list.iter().filter_map(|entry| {
            let name = entry.get("product")?.as_str()?;
            let percent = json_number(entry.get("usagePercent"))?;
            Some(format!("{} {}%", product_name(name), percent.round() as i64))
        }).collect()
    }).unwrap_or_default();
    if !products.is_empty() {
        bits.push(products.join(" · "));
    }
    Quota::ready(used, bits.join(" · "))
}

pub fn parse_cursor(bytes: &[u8]) -> Quota {
    let Ok(root) = serde_json::from_slice::<Value>(bytes) else { return Quota::failed("Couldn't read Cursor usage") };
    let plan = root.get("planUsage").or_else(|| root.get("individualUsage").and_then(|v| v.get("plan")));
    let Some(used) = plan.and_then(|plan| json_number(plan.get("totalPercentUsed"))) else {
        if let Some(message) = root.get("displayMessage").and_then(Value::as_str).filter(|m| !m.is_empty()) {
            return Quota::failed(message);
        }
        return Quota::failed("Cursor didn't return a usage window");
    };
    let mut bits = Vec::new();
    if let Some(message) = root.get("displayMessage").and_then(Value::as_str).filter(|m| !m.is_empty()) {
        bits.push(message.to_string());
    } else if let Some(reset) = resets(parse_date(root.get("billingCycleEnd"))) {
        bits.push(reset);
    }
    Quota::ready(used, bits.join(" · "))
}

fn product_name(raw: &str) -> String {
    match raw {
        "GrokBuild" => "Build".into(),
        "GrokChat" => "Chat".into(),
        "Api" | "API" => "API".into(),
        other => other.replace("Grok", ""),
    }
}

fn window_name(seconds: Option<f64>) -> String {
    let Some(seconds) = seconds.filter(|s| *s > 0.0) else { return "Window".into() };
    let hours = seconds / 3600.0;
    if (hours - 5.0).abs() < 0.5 {
        "5h".into()
    } else if (hours - 24.0 * 7.0).abs() < 6.0 {
        "week".into()
    } else if (24.0 * 27.0..=24.0 * 32.0).contains(&hours) {
        "month".into()
    } else if hours >= 48.0 {
        format!("{}d", (hours / 24.0).round() as i64)
    } else {
        format!("{}h", (hours.round() as i64).max(1))
    }
}

fn resets(ts: Option<i64>) -> Option<String> {
    ts.map(|ts| format!("resets {} {}", clock::day_month(ts), clock::clock(ts, false)))
}

fn parse_date(value: Option<&Value>) -> Option<i64> {
    if let Some(seconds) = json_number(value) {
        if seconds > 1_000_000_000.0 {
            return Some(seconds as i64);
        }
    }
    let text = value?.as_str()?;
    clock::parse_iso(text)
}

fn json_number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

fn json_file(relative: &str) -> Option<Value> {
    json_at(&home().join(relative))
}

fn json_at(path: &std::path::Path) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn grok_token() -> Option<(String, i64)> {
    let file = json_file(".grok/auth.json")?;
    let object = file.as_object()?;
    let mut best: Option<(String, i64)> = None;
    for value in object.values() {
        let Some(entry) = value.as_object() else { continue };
        let Some(key) = entry.get("key").and_then(Value::as_str).filter(|k| !k.is_empty()) else { continue };
        let expires = parse_date(entry.get("expires_at")).unwrap_or(0);
        if best.as_ref().is_none_or(|(_, when)| expires > *when) {
            best = Some((key.into(), expires));
        }
    }
    best
}

fn grok_version() -> String {
    if let Some(version) = json_file(".grok/version.json").and_then(|v| v.get("version").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)) {
        return version;
    }
    // shortcut: the billing host rejects old client versions, bump when requests come back outdated
    "1.0.70".into()
}

fn cursor_token() -> Option<String> {
    let path = home().join("Library/Application Support/Cursor/User/globalStorage/state.vscdb");
    if !path.exists() {
        return None;
    }
    sqlite_text(&path, "SELECT value FROM ItemTable WHERE key = 'cursorAuth/accessToken' LIMIT 1")
}

fn jwt_claim(token: &str, claim: &str) -> Option<String> {
    let mut parts = token.split('.');
    let _ = parts.next()?;
    let payload = parts.next()?;
    let bytes = b64url_decode(payload)?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    value.get(claim).and_then(Value::as_str).map(str::to_string)
}

fn b64url_decode(text: &str) -> Option<Vec<u8>> {
    let mut padded = text.replace('-', "+").replace('_', "/");
    while padded.len() % 4 != 0 {
        padded.push('=');
    }
    let bytes = padded.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 4 <= bytes.len() {
        let vals: Vec<i32> = bytes[i..i + 4].iter().map(|byte| decode_digit(*byte)).collect();
        if vals.iter().any(|v| *v < 0 && *v != -2) {
            return None;
        }
        let (a, b, c, d) = (vals[0].max(0), vals[1].max(0), vals[2].max(0), vals[3].max(0));
        let n = (a << 18) | (b << 12) | (c << 6) | d;
        out.push((n >> 16) as u8);
        if bytes[i + 2] != b'=' {
            out.push((n >> 8) as u8);
        }
        if bytes[i + 3] != b'=' {
            out.push(n as u8);
        }
        i += 4;
    }
    Some(out)
}

fn decode_digit(byte: u8) -> i32 {
    match byte {
        b'A'..=b'Z' => (byte - b'A') as i32,
        b'a'..=b'z' => (byte - b'a' + 26) as i32,
        b'0'..=b'9' => (byte - b'0' + 52) as i32,
        b'+' => 62,
        b'/' => 63,
        b'=' => -2,
        _ => -1,
    }
}

fn clock_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

#[link(name = "sqlite3")]
unsafe extern "C" {
    fn sqlite3_open_v2(filename: *const i8, db: *mut *mut c_void, flags: i32, vfs: *const c_void) -> i32;
    fn sqlite3_close(db: *mut c_void) -> i32;
    fn sqlite3_prepare_v2(db: *mut c_void, sql: *const i8, len: i32, stmt: *mut *mut c_void, tail: *mut *const i8) -> i32;
    fn sqlite3_step(stmt: *mut c_void) -> i32;
    fn sqlite3_column_text(stmt: *mut c_void, col: i32) -> *const i8;
    fn sqlite3_finalize(stmt: *mut c_void) -> i32;
}

fn sqlite_text(path: &std::path::Path, sql: &str) -> Option<String> {
    let mut c_path = path.to_string_lossy().into_owned();
    c_path.push('\0');
    let mut sql = sql.to_string();
    sql.push('\0');
    let mut db: *mut c_void = std::ptr::null_mut();
    let opened = unsafe { sqlite3_open_v2(c_path.as_ptr() as *const i8, &mut db, 1, std::ptr::null()) };
    if opened != 0 || db.is_null() {
        return None;
    }
    let mut stmt: *mut c_void = std::ptr::null_mut();
    let prepared = unsafe { sqlite3_prepare_v2(db, sql.as_ptr() as *const i8, -1, &mut stmt, std::ptr::null_mut()) };
    if prepared != 0 {
        unsafe { sqlite3_close(db) };
        return None;
    }
    let step = unsafe { sqlite3_step(stmt) };
    let text = if step == 100 {
        let ptr = unsafe { sqlite3_column_text(stmt, 0) };
        if ptr.is_null() { None } else { Some(unsafe { std::ffi::CStr::from_ptr(ptr) }.to_string_lossy().trim().to_string()) }
    } else {
        None
    };
    unsafe {
        sqlite3_finalize(stmt);
        sqlite3_close(db);
    }
    text.filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsers_match_the_swift_fixtures() {
        let codex = parse_codex(br#"{"plan_type":"plus","rate_limit":{"primary_window":{"used_percent":27,"limit_window_seconds":18000,"reset_at":1782770922},"secondary_window":{"used_percent":4,"limit_window_seconds":604800,"reset_at":1783357722}}}"#);
        assert_eq!(codex.percent, Some(27.0));
        assert!(codex.detail.starts_with("Plus · 5h · week 4% · resets "));
        let claude = parse_claude(&serde_json::from_slice(br#"{"cachedUsageUtilization":{"fetchedAtMs":1700000000000,"utilization":{"five_hour":{"utilization":33},"seven_day":{"utilization":13}}}}"#).unwrap());
        assert_eq!(claude.percent, Some(33.0));
        assert!(claude.detail.contains("5h 33%"));
        let grok = parse_grok(br#"{"config":{"creditUsagePercent":21,"currentPeriod":{"end":"2026-10-28T13:13:32.900673+00:00"},"productUsage":[{"product":"GrokBuild","usagePercent":17},{"product":"GrokChat","usagePercent":4}]}}"#);
        assert_eq!(grok.percent, Some(21.0));
        assert!(grok.detail.contains("Build 17%"));
        let cursor = parse_cursor(br#"{"planUsage":{"totalPercentUsed":1.112},"displayMessage":"You've used 1% of your included usage"}"#);
        assert_eq!(cursor.percent, Some(1.112));
        assert!(cursor.detail.contains("included usage"));
        assert!(parse_codex(b"{}").percent.is_none());
    }
}
