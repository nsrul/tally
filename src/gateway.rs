//! Spend-log reader. The key goes only to a screened https host.

use crate::clock;
use crate::host::{self, Verdict};
use crate::model::{Model, ModelTotal, UsageRequest};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

pub const ROW_CAP: usize = 2_000;
pub const TRUNCATION_NOTICE: &str = "Showing the first 2,000 requests.";
pub const MEMBER_NOTICE: &str = "Member key · totals only";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GatewayVersion {
    V11062,
    V1496,
    Connector,
}

impl GatewayVersion {
    pub fn parse(raw: &str) -> Self {
        match raw {
            "1.49.6" => Self::V1496,
            "connector" => Self::Connector,
            _ => Self::V11062,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::V11062 => "1.106.2",
            Self::V1496 => "1.49.6",
            Self::Connector => "connector",
        }
    }

    pub fn title(self) -> String {
        match self {
            Self::Connector => "Connector".into(),
            other => format!("LiteLLM {}", other.key()),
        }
    }

    pub fn spend_path(self) -> &'static str {
        match self {
            Self::V11062 => "/spend/logs/v2",
            Self::V1496 => "/spend/logs",
            Self::Connector => "/tally/v1/requests",
        }
    }

    pub fn all() -> [Self; 3] {
        [Self::V11062, Self::V1496, Self::Connector]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
    pub action: String,
}

impl Failure {
    pub fn new(message: impl Into<String>, action: impl Into<String>) -> Self {
        Self { message: message.into(), action: action.into() }
    }

    pub fn http(status: u16) -> Self {
        match status {
            401 => Self::new("The gateway rejected this API key.", "Paste the virtual key again."),
            403 => Self::new("This key cannot read spend logs.", "Allow this key to read spend logs."),
            404 => Self::new("The spend route was not found. The proxy may be hiding it.", "Expose the spend-log route. A proxy may be hiding it."),
            _ => Self::new(format!("The gateway returned HTTP {status}."), "Confirm the spend URL and that this key can read spend logs."),
        }
    }

    pub fn unreachable() -> Self {
        Self::new("Couldn’t reach the gateway.", "Confirm the spend URL is reachable.")
    }
    pub fn login_page() -> Self {
        Self::new("The gateway returned a login page, not spend data.", "Point the spend URL at the spend-log route, not the login page.")
    }
    pub fn daily_totals() -> Self {
        Self::new("This URL returned daily totals, not requests.", "Point the spend URL at request rows. Daily totals cannot be listed as requests.")
    }
    pub fn unsupported() -> Self {
        Self::new("This response is not a supported spend log.", "Return request rows that include a request id.")
    }
    pub fn member_route() -> Self {
        Self::new("The gateway returned incomplete or invalid member spend totals.", "Return daily_spend and either monthly_spend or this key’s spend from /key/info.")
    }
    pub fn invalid_url() -> Self {
        Self::new("Enter an https spend URL.", "Enter an https spend URL.")
    }
    pub fn same_destination() -> Self {
        Self::new("The spend URL and the key page must be different.", "Use a key page URL that is not the spend URL.")
    }
    pub fn unapproved() -> Self {
        Self::new("Confirm this spend host before the saved key is sent.", "Review the spend host, then confirm that the saved key may be sent there.")
    }
    pub fn private_address() -> Self {
        Self::new("This host is a private or metadata address. The key was not sent.", "Use a public https spend URL. A private gateway needs a connector.")
    }
    pub fn unresolved() -> Self {
        Self::new("Couldn’t resolve this host. The key was not sent.", "Check the address and try again.")
    }
    pub fn redirected() -> Self {
        Self::new("The gateway redirected away from the approved host. The key was not sent there.", "Point the spend URL at the host that serves spend logs.")
    }
    pub fn profile_refused() -> Self {
        Self::new("The profile host refused the download. No API key was sent.", "Publish the profile so it can be downloaded without a key.")
    }
    pub fn profile_missing() -> Self {
        Self::new("The hosted profile was not found.", "Confirm the profile address and that the file is published.")
    }
    pub fn profile_redirected() -> Self {
        Self::new("The profile host redirected to another host. The file was not downloaded.", "Host the profile at the address in the setup link.")
    }
    pub fn profile_unreachable() -> Self {
        Self::new("Couldn’t reach the profile host.", "Confirm the hosted profile address is reachable.")
    }
    pub fn profile_private() -> Self {
        Self::new("This profile address is a private or metadata host. It was not downloaded.", "Host the profile at a public https address.")
    }
    pub fn profile_too_large() -> Self {
        Self::new("The hosted profile is larger than 64 KB.", "Export the profile from Tally and host that file.")
    }
    pub fn profile_http(status: u16) -> Self {
        Self::new(format!("The profile host returned HTTP {status}."), "Confirm the hosted profile address.")
    }
    pub fn link(label: &str) -> Self {
        Self::new(format!("Enter an https {label}."), format!("Use an https {label}."))
    }
    pub fn tracking_rejected() -> Self {
        Self::new("The operator did not issue a tracking key.", "Sign in again.")
    }
}

#[derive(Clone, Debug)]
pub struct MemberSpend {
    pub today: f64,
    pub month: f64,
    pub today_models: Vec<ModelTotal>,
    pub month_models: Vec<ModelTotal>,
}

#[derive(Clone, Debug)]
pub struct Read {
    pub requests: Vec<UsageRequest>,
    pub truncated: bool,
    pub member: Option<MemberSpend>,
}

#[derive(Clone, Debug)]
pub struct HttpsUrl {
    pub host: String,
    pub port: u16,
    pub path: String,
    pub query: String,
    pub userinfo: bool,
}

impl HttpsUrl {
    pub fn origin(&self) -> String {
        if self.port == 443 {
            format!("https://{}", self.host)
        } else {
            format!("https://{}:{}", self.host, self.port)
        }
    }

    pub fn string(&self) -> String {
        let mut url = format!("{}{}", self.origin(), self.path);
        if !self.query.is_empty() {
            url.push('?');
            url.push_str(&self.query);
        }
        url
    }
}

pub fn parse_https(raw: &str) -> Option<HttpsUrl> {
    let trimmed = raw.trim();
    let rest = trimmed.strip_prefix("https://")?;
    if rest.is_empty() {
        return None;
    }
    let (authority, after) = match rest.split_once('/') {
        Some((authority, path)) => (authority, format!("/{path}")),
        None => (rest, String::new()),
    };
    let authority = authority.split_once('#').map(|(a, _)| a).unwrap_or(authority);
    let (path_query, _) = after.split_once('#').map(|(p, _)| (p.to_string(), ())).unwrap_or((after, ()));
    let (path, query) = match path_query.split_once('?') {
        Some((path, query)) => (path.to_string(), query.to_string()),
        None => (path_query, String::new()),
    };
    if authority.is_empty() {
        return None;
    }
    let userinfo = authority.contains('@');
    let hostport = authority.rsplit_once('@').map(|(_, host)| host).unwrap_or(authority);
    if hostport.is_empty() {
        return None;
    }
    let (host, port) = split_host_port(hostport)?;
    if host.is_empty() {
        return None;
    }
    Some(HttpsUrl { host: host.to_ascii_lowercase(), port, path: if path.is_empty() { "/".into() } else { path }, query, userinfo })
}

fn split_host_port(hostport: &str) -> Option<(&str, u16)> {
    if let Some(rest) = hostport.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        if let Some(port) = after.strip_prefix(':') {
            Some((host, port.parse().ok()?))
        } else if after.is_empty() {
            Some((host, 443))
        } else {
            None
        }
    } else if let Some((host, port)) = hostport.rsplit_once(':') {
        if port.chars().all(|ch| ch.is_ascii_digit()) {
            Some((host, port.parse().ok()?))
        } else {
            Some((hostport, 443))
        }
    } else {
        Some((hostport, 443))
    }
}

pub fn host_key(raw: &str) -> String {
    let Some(url) = parse_https(raw.trim()) else { return String::new() };
    format!("{}|{}", url.host, url.port)
}

pub fn origin_of(raw: &str) -> String {
    parse_https(raw).map(|url| url.origin()).unwrap_or_default()
}

pub fn report_host(raw: &str) -> String {
    let Some(url) = parse_https(raw.trim()) else { return "unknown".into() };
    if url.port != 443 { format!("{}:{}", url.host, url.port) } else { url.host }
}

pub fn preset_spend_url(gateway: &str, version: GatewayVersion) -> String {
    let Some(mut url) = parse_https(gateway) else { return String::new() };
    if url.userinfo {
        return String::new();
    }
    url.path = version.spend_path().into();
    url.query.clear();
    url.string()
}

pub fn same_destination(left: &str, right: &str) -> bool {
    let (Some(left), Some(right)) = (parse_https(left), parse_https(right)) else { return false };
    identity(&left) == identity(&right)
}

fn identity(url: &HttpsUrl) -> String {
    let mut path = url.path.clone();
    if path.len() > 1 && path.ends_with('/') {
        path.pop();
    }
    format!("https|{}|{}|{path}", url.host, url.port)
}

pub fn screen(spend: &str, key_page: &str, help: &str, authorization: &str, token: &str, revocation: &str) -> Option<Failure> {
    let spend = spend.trim();
    let Some(url) = parse_https(spend) else { return Some(Failure::invalid_url()) };
    if url.userinfo {
        return Some(Failure::invalid_url());
    }
    if same_destination(spend, key_page) {
        return Some(Failure::same_destination());
    }
    if let Some(failure) = host_failure(&url.host) {
        return Some(failure);
    }
    for (raw, label) in [(key_page, "key page URL"), (help, "help URL"), (authorization, "authorization URL"), (token, "token URL"), (revocation, "revocation URL")] {
        if let Some(failure) = screen_link(raw, label) {
            return Some(failure);
        }
    }
    None
}

pub fn screen_link(raw: &str, label: &str) -> Option<Failure> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let Some(url) = parse_https(trimmed) else { return Some(Failure::link(label)) };
    if url.userinfo {
        return Some(Failure::link(label));
    }
    host_failure(&url.host)
}

fn host_failure(host: &str) -> Option<Failure> {
    match host::classify(host) {
        Verdict::Allowed => None,
        Verdict::Blocked => Some(Failure::private_address()),
        Verdict::Unresolved => Some(Failure::unresolved()),
    }
}

pub fn window_start(now: i64) -> i64 {
    let month = clock::local_month_start(now);
    let thirty = clock::local_add_days(now, -30);
    month.min(thirty)
}

pub fn page_url(spend: &str, version: GatewayVersion, page: i32, now: i64) -> Option<String> {
    let mut url = parse_https(spend)?;
    if version == GatewayVersion::V11062 {
        let start = clock::stamp_utc(window_start(now));
        let end = clock::stamp_utc(now);
        url.query = format!("start_date={start}&end_date={end}&page={page}&page_size=200").replace(' ', "%20");
    } else if version == GatewayVersion::Connector {
        let start = clock::stamp_utc(window_start(now));
        let end = clock::stamp_utc(now);
        url.query = format!("start={start}&end={end}").replace(' ', "%20");
    } else {
        url.query.clear();
    }
    Some(url.string())
}

pub fn member_url(spend: &str, path: &str) -> Option<String> {
    let mut url = parse_https(&origin_of(spend))?;
    url.path = path.into();
    url.query.clear();
    Some(url.string())
}

#[derive(Clone, Debug)]
pub enum Body {
    Page(Vec<Map<String, Value>>, i64),
    Rows(Vec<Map<String, Value>>),
    DailyTotals,
    LoginPage,
    Unsupported,
}

pub fn classify(bytes: &[u8]) -> Body {
    if is_html(bytes) {
        return Body::LoginPage;
    }
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else { return Body::Unsupported };
    if let Some(page) = value.as_object() {
        let Some(rows) = page.get("data").and_then(Value::as_array) else { return Body::Unsupported };
        let rows: Vec<Map<String, Value>> = rows.iter().filter_map(|row| row.as_object().cloned()).collect();
        if rows.len() != page.get("data").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0) {
            return Body::Unsupported;
        }
        if !rows.is_empty() && rows.iter().all(is_daily_total) {
            return Body::DailyTotals;
        }
        if rows.iter().all(is_request_row) {
            let pages = number(page.get("total_pages")).max(1.0) as i64;
            return Body::Page(rows, pages.max(1));
        }
        return Body::Unsupported;
    }
    if let Some(list) = value.as_array() {
        let rows: Vec<Map<String, Value>> = list.iter().filter_map(|row| row.as_object().cloned()).collect();
        if rows.len() != list.len() {
            return Body::Unsupported;
        }
        if rows.is_empty() || rows.iter().all(is_request_row) {
            return Body::Rows(rows);
        }
        if rows.iter().all(is_daily_total) {
            return Body::DailyTotals;
        }
    }
    Body::Unsupported
}

pub fn contract_rows(bytes: &[u8]) -> Result<Vec<Map<String, Value>>, Failure> {
    if is_html(bytes) {
        return Err(Failure::login_page());
    }
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else { return Err(Failure::unsupported()) };
    let Some(object) = value.as_object() else { return Err(Failure::unsupported()) };
    if number(object.get("format")) as i64 != 1 {
        return Err(Failure::unsupported());
    }
    let Some(events) = object.get("events").and_then(Value::as_array) else { return Err(Failure::unsupported()) };
    let rows: Vec<Map<String, Value>> = events.iter().filter_map(|event| event.as_object()).map(|event| {
        let mut row = Map::new();
        row.insert("request_id".into(), Value::String(text(event.get("id"))));
        row.insert("startTime".into(), Value::String(text(event.get("time"))));
        row.insert("model".into(), Value::String(text(event.get("model"))));
        row.insert("prompt_tokens".into(), event.get("input").cloned().unwrap_or(Value::from(0)));
        row.insert("completion_tokens".into(), event.get("output").cloned().unwrap_or(Value::from(0)));
        row.insert("spend".into(), event.get("spend").cloned().unwrap_or(Value::from(0)));
        row.insert("status".into(), event.get("status").cloned().unwrap_or(Value::from(200)));
        row.insert("session_id".into(), Value::String(text(event.get("session"))));
        row
    }).collect();
    if !rows.iter().all(is_request_row) {
        return Err(Failure::unsupported());
    }
    Ok(rows)
}

pub fn role_refusal(bytes: &[u8]) -> bool {
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else { return false };
    let Some(object) = value.as_object() else { return false };
    let message = if let Some(error) = object.get("error").and_then(Value::as_object) {
        text(error.get("message"))
    } else {
        text(object.get("detail"))
    };
    let lower = message.to_ascii_lowercase();
    lower.contains("proxy admin") || lower.contains("your role=")
}

pub fn member_spend(daily: &[u8], key_info: Option<&[u8]>) -> Option<MemberSpend> {
    let value: Value = serde_json::from_slice(daily).ok()?;
    let object = value.as_object()?;
    if object.get("error").is_some() {
        return None;
    }
    let today = spend_amount(object.get("daily_spend"))?;
    let mut info = Map::new();
    if object.get("monthly_spend").is_none() {
        if let Some(key_info) = key_info {
            let envelope: Value = serde_json::from_slice(key_info).ok()?;
            let envelope = envelope.as_object()?;
            if envelope.get("error").is_some() {
                return None;
            }
            info = envelope.get("info").and_then(Value::as_object).cloned().unwrap_or_else(|| envelope.clone());
        }
    }
    let month = spend_amount(object.get("monthly_spend").or_else(|| info.get("spend")))?;
    Some(MemberSpend {
        today,
        month,
        today_models: model_map(object.get("model_spend_today")),
        month_models: model_map(object.get("model_spend_month").or_else(|| info.get("model_spend"))),
    })
}

pub fn finish(rows: Vec<Map<String, Value>>, now: i64, version: GatewayVersion) -> Read {
    let mut requests = deduped(parse_rows(&rows, now));
    if version == GatewayVersion::V1496 || version == GatewayVersion::Connector {
        let start = window_start(now);
        requests.retain(|request| request.time >= start && request.time <= now);
    }
    let mut truncated = false;
    if requests.len() > ROW_CAP {
        requests.sort_by(|a, b| b.time.cmp(&a.time));
        requests.truncate(ROW_CAP);
        truncated = true;
    }
    Read { requests, truncated, member: None }
}

fn deduped(requests: Vec<UsageRequest>) -> Vec<UsageRequest> {
    let mut seen = BTreeSet::new();
    let mut kept = Vec::new();
    for request in requests {
        if request.request_id.is_empty() || seen.insert(request.request_id.clone()) {
            kept.push(request);
        }
    }
    kept
}

fn parse_rows(rows: &[Map<String, Value>], now: i64) -> Vec<UsageRequest> {
    rows.iter().enumerate().map(|(index, row)| UsageRequest {
        id: index as i64 + 1,
        time: date(row.get("startTime").or_else(|| row.get("start_time"))).unwrap_or(now),
        model: Model::new(&text(row.get("model"))),
        conversation: conversation(row),
        input: token_count(row.get("prompt_tokens")),
        output: token_count(row.get("completion_tokens")),
        cost: number(row.get("spend")),
        status: status_code(row.get("status")),
        request_id: text(row.get("request_id")),
    }).collect()
}

fn conversation(row: &Map<String, Value>) -> String {
    if let Some(session) = row.get("session_id").and_then(Value::as_str) {
        let trimmed = session.trim();
        if !trimmed.is_empty() {
            return trimmed.into();
        }
    }
    if let Some(tags) = row.get("request_tags").and_then(Value::as_array) {
        if let Some(tag) = tags.iter().filter_map(Value::as_str).map(str::trim).find(|tag| !tag.is_empty() && !tag.starts_with("User-Agent")) {
            return tag.into();
        }
    }
    "—".into()
}

fn status_code(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::String(text)) => {
            if let Ok(code) = text.parse::<i64>() {
                code
            } else if text.is_empty() || text.eq_ignore_ascii_case("success") {
                200
            } else {
                500
            }
        }
        Some(Value::Number(number)) => number.as_i64().or_else(|| number.as_f64().map(|n| n as i64)).unwrap_or(200),
        Some(Value::Bool(true)) => 1,
        _ => 200,
    }
}

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

fn number(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Number(number)) => number.as_f64().unwrap_or(0.0),
        Some(Value::String(text)) => text.parse().unwrap_or(0.0),
        Some(Value::Bool(_)) => 0.0,
        _ => 0.0,
    }
}

/// shortcut: counts above i64::MAX clamp. Swift trapped on Int(Double) past Int.max.
fn token_count(value: Option<&Value>) -> i64 {
    let amount = number(value);
    if !amount.is_finite() || amount <= 0.0 {
        return 0;
    }
    if amount >= i64::MAX as f64 {
        i64::MAX
    } else {
        amount as i64
    }
}

fn date(value: Option<&Value>) -> Option<i64> {
    let Value::String(text) = value? else { return None };
    clock::parse_iso(text).or_else(|| clock::parse_space_utc(text))
}

fn is_html(bytes: &[u8]) -> bool {
    let prefix = &bytes[..bytes.len().min(256)];
    let text = String::from_utf8_lossy(prefix).trim().to_ascii_lowercase();
    text.starts_with('<') || text.contains("<html")
}

fn is_request_row(row: &Map<String, Value>) -> bool {
    row.get("request_id").and_then(Value::as_str).is_some_and(|id| !id.trim().is_empty())
}

fn is_daily_total(row: &Map<String, Value>) -> bool {
    !is_request_row(row) && row.contains_key("spend") && (row.contains_key("users") || row.contains_key("models"))
}

fn spend_amount(value: Option<&Value>) -> Option<f64> {
    let amount = match value {
        Some(Value::Bool(_)) | None => return None,
        Some(Value::Number(number)) => number.as_f64()?,
        Some(Value::String(text)) => text.parse().ok()?,
        _ => return None,
    };
    (amount.is_finite() && amount >= 0.0).then_some(amount)
}

fn model_map(value: Option<&Value>) -> Vec<ModelTotal> {
    let Some(object) = value.and_then(Value::as_object) else { return Vec::new() };
    let mut totals: Vec<ModelTotal> = object.iter().filter_map(|(key, raw)| {
        let name = key.trim();
        if name.is_empty() {
            return None;
        }
        let (cost, requests) = if let Some(row) = raw.as_object() {
            (number(row.get("spend").or_else(|| row.get("cost")).or_else(|| row.get("total_spend"))), token_count(row.get("requests").or_else(|| row.get("count"))))
        } else {
            (number(Some(raw)), 0)
        };
        Some(ModelTotal { model: Model::new(name), requests, cost })
    }).collect();
    totals.sort_by(|a, b| b.cost.partial_cmp(&a.cost).unwrap_or(std::cmp::Ordering::Equal));
    totals
}

pub fn daily_needs_key_info(bytes: &[u8]) -> bool {
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else { return false };
    let Some(object) = value.as_object() else { return false };
    object.get("error").is_none() && spend_amount(object.get("daily_spend")).is_some() && object.get("monthly_spend").is_none()
}

#[derive(Clone, Debug)]
pub struct Credential {
    pub access_token: String,
    pub expires_in: f64,
    pub refresh_token: Option<String>,
    pub scope: String,
}

pub fn parse_token(bytes: &[u8]) -> Result<Credential, Failure> {
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else { return Err(Failure::tracking_rejected()) };
    let Some(object) = value.as_object() else { return Err(Failure::tracking_rejected()) };
    let Some(access) = object.get("access_token").and_then(Value::as_str).filter(|text| !text.is_empty()) else {
        return Err(Failure::tracking_rejected());
    };
    let expires = match object.get("expires_in") {
        Some(Value::Number(number)) => number.as_f64().unwrap_or(0.0),
        Some(Value::String(text)) => text.parse().unwrap_or(0.0),
        _ => 0.0,
    };
    if expires <= 0.0 {
        return Err(Failure::tracking_rejected());
    }
    let refresh = object.get("refresh_token").and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_string);
    let raw_scope = object.get("scope").and_then(Value::as_str).unwrap_or("").trim();
    let scope = if raw_scope == "this user" || raw_scope == "team" { raw_scope } else { "this key" };
    Ok(Credential { access_token: access.into(), expires_in: expires, refresh_token: refresh, scope: scope.into() })
}

pub fn is_expired(expiry: f64, now: f64) -> bool {
    expiry > 0.0 && now >= expiry
}

pub fn code_challenge(verifier: &str) -> String {
    b64url(&coffee::crypto::sha256(verifier.as_bytes()))
}

pub fn random_token(count: usize) -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-._~";
    let mut bytes = vec![0u8; count];
    if let Ok(mut file) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        let _ = file.read_exact(&mut bytes);
    }
    bytes.into_iter().map(|byte| ALPHABET[(byte as usize) % ALPHABET.len()] as char).collect()
}

pub fn authorize_url(endpoint: &str, client_id: &str, state: &str, challenge: &str) -> Option<String> {
    let mut url = parse_https(endpoint)?;
    if url.userinfo {
        return None;
    }
    url.query = form_query(&[
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", "tally://callback"),
        ("state", state),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("scope", "spend.read"),
    ]);
    Some(url.string())
}

pub fn code_form(client_id: &str, code: &str, verifier: &str) -> String {
    form(&[("grant_type", "authorization_code"), ("code", code), ("redirect_uri", "tally://callback"), ("client_id", client_id), ("code_verifier", verifier)])
}

pub fn refresh_form(client_id: &str, refresh: &str) -> String {
    form(&[("grant_type", "refresh_token"), ("refresh_token", refresh), ("client_id", client_id)])
}

pub fn revoke_form(token: &str) -> String {
    form(&[("token", token), ("token_type_hint", "refresh_token")])
}

fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(key, value)| format!("{}={}", encode(key), encode(value))).collect::<Vec<_>>().join("&")
}

fn form_query(pairs: &[(&str, &str)]) -> String {
    form(pairs)
}

fn encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if matches!(byte, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn b64url(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let mut n = (chunk[0] as u32) << 16;
        if chunk.len() > 1 {
            n |= (chunk[1] as u32) << 8;
        }
        if chunk.len() > 2 {
            n |= chunk[2] as u32;
        }
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        }
    }
    out.replace('+', "-").replace('/', "_")
}

pub fn setup_link(hosted: &str) -> Result<String, Failure> {
    let url = parse_https(hosted).ok_or_else(|| Failure::new("Enter an https address for the hosted profile.", "Host the exported JSON at an https address."))?;
    if url.userinfo {
        return Err(Failure::new("The profile address must not include a username or password.", "Remove the username and password from the address."));
    }
    if host::blocked_name(&url.host) || (host::is_numeric(&url.host) && host::blocked_address(&url.host)) {
        return Err(Failure::profile_private());
    }
    Ok(format!("tally://connect?url={}", encode(&url.string())))
}

pub fn profile_url_from_link(link: &str) -> Option<String> {
    let rest = link.trim().strip_prefix("tally://")?.strip_prefix("connect")?;
    let query = rest.trim_start_matches(['/', '?']);
    let raw = query.split('&').find_map(|pair| pair.strip_prefix("url="))?;
    let decoded = percent_decode(raw);
    let url = parse_https(&decoded)?;
    if url.userinfo {
        return None;
    }
    Some(url.string())
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

const SECRET_KEYS: &[&str] = &[
    "apikey", "api_key", "token", "secret", "password", "authorization", "bearer", "master_key", "masterkey", "access_token", "refresh_token",
];

pub fn contains_secret(value: &Value) -> bool {
    match value {
        Value::Object(object) => object.iter().any(|(key, child)| SECRET_KEYS.contains(&key.to_ascii_lowercase().as_str()) || contains_secret(child)),
        Value::Array(list) => list.iter().any(contains_secret),
        _ => false,
    }
}

#[derive(Clone, Debug, Deserialize, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionProfile {
    pub format: i64,
    pub organization: String,
    pub adapter: String,
    pub auth: String,
    pub endpoints: Vec<Endpoint>,
    #[serde(default, rename = "keyPageURL")]
    pub key_page_url: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default, rename = "helpURL")]
    pub help_url: String,
    pub scope: String,
    #[serde(default)]
    pub window: String,
    #[serde(default)]
    pub freshness: String,
    #[serde(default, rename = "authorizationURL")]
    pub authorization_url: Option<String>,
    #[serde(default, rename = "tokenURL")]
    pub token_url: Option<String>,
    #[serde(default, rename = "revocationURL")]
    pub revocation_url: Option<String>,
    #[serde(default, rename = "clientID")]
    pub client_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, serde::Serialize, PartialEq)]
pub struct Endpoint {
    pub url: String,
    pub capability: String,
    pub credential: String,
}

impl ConnectionProfile {
    pub fn spend_url(&self) -> &str {
        self.endpoints.first().map(|endpoint| endpoint.url.as_str()).unwrap_or("")
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Failure> {
        let value: Value = serde_json::from_slice(bytes).map_err(|_| not_profile())?;
        if contains_secret(&value) {
            return Err(Failure::new("This profile contains a secret. Remove it and share the file again.", "Delete the key from the file. Each person uses their own."));
        }
        let profile: Self = serde_json::from_slice(bytes).map_err(|_| not_profile())?;
        if let Some(failure) = profile.validated() {
            return Err(failure);
        }
        Ok(profile)
    }

    pub fn validated(&self) -> Option<Failure> {
        if self.format != 1 {
            return Some(Failure::new("This profile version is not supported.", "Ask the operator for a current Tally profile."));
        }
        if !matches!(self.adapter.as_str(), "1.106.2" | "1.49.6" | "connector") {
            return Some(Failure::new("This profile names an unsupported adapter.", "Use LiteLLM 1.49.6, LiteLLM 1.106.2, or a connector."));
        }
        if self.auth != "apiKey" {
            return Some(Failure::new("This profile uses an authentication method Tally does not support.", "Use a personal API key."));
        }
        if self.endpoints.len() != 1 {
            return Some(Failure::new("This profile must name one spend endpoint.", "Include the spend-log URL only."));
        }
        let endpoint = &self.endpoints[0];
        if endpoint.capability != "spend" || endpoint.credential != "apiKey" {
            return Some(Failure::new("This profile asks Tally to call an endpoint it does not use.", "Name the spend-log URL and the apiKey slot."));
        }
        if literal(&endpoint.url, "spend URL", false).is_some() {
            return literal(&endpoint.url, "spend URL", false);
        }
        if let Some(failure) = literal(&self.key_page_url, "key page URL", true) {
            return Some(failure);
        }
        if !self.key_page_url.trim().is_empty() && same_destination(&endpoint.url, &self.key_page_url) {
            return Some(Failure::same_destination());
        }
        if let Some(failure) = literal(&self.help_url, "help URL", true) {
            return Some(failure);
        }
        let authorization = self.authorization_url.as_deref().unwrap_or("").trim();
        let token = self.token_url.as_deref().unwrap_or("").trim();
        let revocation = self.revocation_url.as_deref().unwrap_or("").trim();
        let client = self.client_id.as_deref().unwrap_or("").trim();
        if !authorization.is_empty() || !token.is_empty() || !client.is_empty() {
            if authorization.is_empty() || token.is_empty() || client.is_empty() {
                return Some(Failure::new("This profile’s sign-in exchange is incomplete.", "Include the authorization URL, the token URL, and the client id."));
            }
        }
        for (raw, label) in [(authorization, "authorization URL"), (token, "token URL"), (revocation, "revocation URL")] {
            if let Some(failure) = literal(raw, label, true) {
                return Some(failure);
            }
        }
        if self.organization.trim().is_empty() {
            return Some(Failure::new("This profile needs an organization name.", "Add the organization name."));
        }
        if self.permissions.is_empty() || self.permissions.iter().any(|item| item.trim().is_empty()) {
            return Some(Failure::new("This profile needs the access it is requesting.", "Name the permission, such as reading spend logs."));
        }
        if !matches!(self.scope.as_str(), "this key" | "this user" | "team") {
            return Some(Failure::new("This profile’s scope must be this key, this user, or team.", "Set the scope to one of those."));
        }
        None
    }
}

fn not_profile() -> Failure {
    Failure::new("This file is not a connection profile.", "Choose the JSON profile exported from Tally.")
}

fn literal(raw: &str, label: &str, empty_allowed: bool) -> Option<Failure> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return if empty_allowed { None } else { Some(Failure::invalid_url()) };
    }
    let Some(url) = parse_https(trimmed) else { return Some(Failure::link(label)) };
    if url.userinfo || host::blocked_name(&url.host) || (host::is_numeric(&url.host) && host::blocked_address(&url.host)) {
        return Some(if label == "spend URL" && url.userinfo { Failure::invalid_url() } else { Failure::private_address() });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_v2_page_and_drops_prompt_bodies() {
        let bytes = br#"{"data":[
          {"request_id":"a","startTime":"2026-10-24 12:00:00","model":"anthropic/claude-sonnet","prompt_tokens":10,"completion_tokens":4,"spend":0.5,"status":"success","session_id":"draft","request_tags":["User-Agent: test"],"messages":[{"role":"user","content":"secret"}]},
          {"request_id":"b","start_time":"2026-10-24 13:00:00","model":"gpt-4o","prompt_tokens":2,"completion_tokens":1,"spend":0.25,"status":"failure","session_id":"","request_tags":["User-Agent: x","review"],"response":"hidden"}
        ],"total_pages":1}"#;
        let Body::Page(rows, pages) = classify(bytes) else { panic!("page") };
        assert_eq!(pages, 1);
        let now = clock::utc(2026, 10, 24, 18, 0, 0);
        let read = finish(rows, now, GatewayVersion::V11062);
        assert_eq!(read.requests.len(), 2);
        assert_eq!(read.requests[0].request_id, "a");
        assert_eq!(read.requests[0].model.id, "anthropic/claude-sonnet");
        assert_eq!(read.requests[0].input, 10);
        assert_eq!(read.requests[0].cost, 0.5);
        assert_eq!(read.requests[0].status, 200);
        assert_eq!(read.requests[0].conversation, "draft");
        assert_eq!(read.requests[1].status, 500);
        assert_eq!(read.requests[1].conversation, "review");
        assert!(read.requests.iter().all(|row| row.conversation != "secret" && row.conversation != "hidden"));
    }

    #[test]
    fn refuses_a_profile_that_carries_a_key() {
        let bytes = br#"{"format":1,"apiKey":"sk-secret","organization":"Acme","adapter":"1.106.2","auth":"apiKey","endpoints":[],"scope":"this key","permissions":["Read spend logs"]}"#;
        let err = ConnectionProfile::decode(bytes).unwrap_err();
        assert!(err.message.contains("secret"));
    }

    #[test]
    fn preset_strips_a_client_base_path() {
        let url = preset_spend_url("https://gateway.example.com/v1", GatewayVersion::V11062);
        assert_eq!(url, "https://gateway.example.com/spend/logs/v2");
        assert!(same_destination("https://gateway.example.com/spend/logs/v2?page=1", "https://gateway.example.com/spend/logs/v2"));
        assert!(!same_destination("https://gateway.example.com/spend/logs/v2", "https://gateway.example.com/key"));
    }
}
