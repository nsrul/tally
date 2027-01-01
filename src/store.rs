//! The menu-bar app's state. The API key stays in the Keychain, never in the settings file.

use crate::format;
use crate::gateway::{self, ConnectionProfile, Failure, GatewayVersion, MemberSpend};
use crate::model::{self, BudgetLevel, DayStart, Ledger, Model, ModelTotal, UsageRequest};
use crate::prefs;
use crate::quota::{self, Quota};
use coffee::http::{self, Task};
use coffee::{Entity, WindowId};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SERVICE: &str = "com.nnayz.tally";
pub const LOCAL_PROFILE_HOST: &str = "This Mac";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuStyle {
    Spend,
    Icon,
    Meter,
}

impl MenuStyle {
    pub fn parse(raw: &str) -> Self {
        match raw {
            "icon" => Self::Icon,
            "meter" => Self::Meter,
            _ => Self::Spend,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::Spend => "spend",
            Self::Icon => "icon",
            Self::Meter => "meter",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Spend => "Today’s spend",
            Self::Icon => "Icon only",
            Self::Meter => "Cost + progress",
        }
    }
    pub fn all() -> [Self; 3] {
        [Self::Spend, Self::Icon, Self::Meter]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    System,
    Light,
    Dark,
}

impl Appearance {
    pub fn parse(raw: &str) -> Self {
        match raw {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
    pub fn all() -> [Self; 3] {
        [Self::System, Self::Light, Self::Dark]
    }
    pub fn dark(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Compact,
    Detailed,
    Alert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    SignedOut,
    Loading,
    Failed,
    Empty,
    Live,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailTab {
    Overview,
    Models,
    Sessions,
    Requests,
}

impl DetailTab {
    pub fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Models => "Models",
            Self::Sessions => "Sessions",
            Self::Requests => "Requests",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateRange {
    Today,
    Last7,
    Last30,
    Month,
}

impl DateRange {
    pub fn title(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Last7 => "Last 7 days",
            Self::Last30 => "Last 30 days",
            Self::Month => "This month",
        }
    }
    pub fn chip(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Last7 => "7 days",
            Self::Last30 => "30 days",
            Self::Month => "Month",
        }
    }
    pub fn all() -> [Self; 4] {
        [Self::Today, Self::Last7, Self::Last30, Self::Month]
    }
    pub fn chips() -> [Self; 3] {
        [Self::Today, Self::Last7, Self::Month]
    }
    pub fn member_chips() -> [Self; 2] {
        [Self::Today, Self::Month]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryView {
    Requests,
    Models,
    Sessions,
    Errors,
}

impl HistoryView {
    pub fn title(self) -> &'static str {
        match self {
            Self::Requests => "All requests",
            Self::Models => "By model",
            Self::Sessions => "By session",
            Self::Errors => "Errors",
        }
    }
    pub fn all() -> [Self; 4] {
        [Self::Requests, Self::Models, Self::Sessions, Self::Errors]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusFilter {
    All,
    Success,
    Errors,
}

impl StatusFilter {
    pub fn title(self) -> &'static str {
        match self {
            Self::All => "Success + errors",
            Self::Success => "Success only",
            Self::Errors => "Errors only",
        }
    }
    pub fn all() -> [Self; 3] {
        [Self::All, Self::Success, Self::Errors]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FetchKind {
    Refresh,
    SignIn,
    Replace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FetchStep {
    Pages,
    Contract,
    MemberDaily,
    MemberInfo,
    Token,
    Profile,
}

struct Rollback {
    key: String,
    signed_in: bool,
    approved: String,
    refresh: Option<String>,
    expiry: f64,
    host: String,
    scope: String,
    kind: FetchKind,
}

pub struct App {
    pub me: Option<Entity<App>>,
    pub ledger: Ledger,
    member: Option<MemberSpend>,
    pub loading: bool,
    pub load_error: Option<String>,
    pub load_failure: Option<Failure>,
    pub load_notice: Option<String>,
    pub signed_in: bool,
    pub last_updated: Option<i64>,
    pub menu_style: MenuStyle,
    pub refresh_seconds: i64,
    pub currency: String,
    pub units_per_usd: f64,
    pub day_start: DayStart,
    pub appearance: Appearance,
    pub daily_budget: f64,
    pub monthly_budget: f64,
    pub warning_threshold: f64,
    pub notify_over: bool,
    pub notify_warning: bool,
    pub snoozed_until: Option<i64>,
    pub model_caps: BTreeMap<String, f64>,
    pub sources: Vec<String>,
    pub quotas: BTreeMap<String, Quota>,
    pub gateway_url: String,
    pub version: GatewayVersion,
    pub spend_custom: String,
    pub key_page: String,
    pub organization: String,
    pub profile_scope: String,
    pub permissions: Vec<String>,
    pub help_url: String,
    pub authorization_url: String,
    pub token_url: String,
    pub revocation_url: String,
    pub client_id: String,
    pub tracking_expiry: f64,
    pub tracking_host: String,
    pub auth_error: Option<String>,
    pending_verifier: Option<String>,
    pending_state: Option<String>,
    pub profile_window: String,
    pub profile_freshness: String,
    pub profile_source: String,
    pub profile_host: String,
    pub hosted_profile_url: String,
    pub setup_error: Option<String>,
    pub profile_error: Option<String>,
    pub setup_failure: Option<Failure>,
    pub loading_setup: bool,
    setup_host: Option<String>,
    pub approved_host: String,
    pub auth_method: String,
    pub api_key: String,
    pub layout: Layout,
    pub detail_tab: DetailTab,
    pub model_period: DateRange,
    pub history_view: HistoryView,
    pub history_range: DateRange,
    pub history_model: String,
    pub history_conversation: String,
    pub history_status: StatusFilter,
    pub history_query: String,
    pub draft_key: String,
    pub key_error: Option<String>,
    pub replacing_key: bool,
    pub show_connect: bool,
    pub settings_tab: usize,
    pub daily_draft: String,
    pub monthly_draft: String,
    pub threshold_draft: String,
    pub rate_draft: String,
    pub cap_draft: String,
    pub status_title: String,
    pub status_id: Option<coffee::StatusItemId>,
    last_auto: i64,
    pub settings_window: Option<WindowId>,
    pub history_window: Option<WindowId>,
    pub connect_window: Option<WindowId>,
    pub timer: Option<coffee::Timer>,
    generation: u64,
    quota_generation: u64,
    setup_generation: u64,
    page: i32,
    collected: Vec<Map<String, Value>>,
    step: Option<FetchStep>,
    kind: FetchKind,
    flight: Option<Task>,
    daily_body: Vec<u8>,
    rollback: Option<Rollback>,
    applying: bool,
    seeded: bool,
    announced_daily: BudgetLevel,
    announced_monthly: BudgetLevel,
}

impl App {
    pub fn load() -> Self {
        let map = prefs::load();
        let currency = {
            let code = prefs::string(&map, "currencyCode");
            if code.is_empty() { "USD".into() } else { code.into() }
        };
        let rate = prefs::number(&map, "unitsPerUSD", 1.0);
        let units = if rate > 0.0 { rate } else { 1.0 };
        let sources = prefs::strings(&map, "enabledSources").unwrap_or_else(|| vec!["gateway".into()]);
        let scope = prefs::string(&map, "profileScope");
        let scope = if matches!(scope, "this key" | "this user" | "team") { scope } else { "this key" };
        let mut app = Self {
            me: None,
            ledger: Ledger::empty(now()),
            member: None,
            loading: false,
            load_error: None,
            load_failure: None,
            load_notice: None,
            signed_in: prefs::bool_key(&map, "signedIn", false),
            last_updated: None,
            menu_style: MenuStyle::parse(prefs::string(&map, "menuBarStyle")),
            refresh_seconds: prefs::number(&map, "refreshSeconds", 60.0) as i64,
            currency,
            units_per_usd: units,
            day_start: DayStart::parse(prefs::string(&map, "dayStart")),
            appearance: Appearance::parse(prefs::string(&map, "appearance")),
            daily_budget: prefs::number(&map, "dailyBudget", 25.0),
            monthly_budget: prefs::number(&map, "monthlyBudget", 600.0),
            warning_threshold: prefs::number(&map, "warningThreshold", 0.8),
            notify_over: prefs::bool_key(&map, "notifyWhenExceeded", true),
            notify_warning: prefs::bool_key(&map, "notifyAtWarning", true),
            snoozed_until: map.get("snoozedUntil").and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|n| n as i64))),
            model_caps: prefs::caps(&map),
            sources,
            quotas: BTreeMap::new(),
            gateway_url: prefs::string(&map, "gatewayURL").into(),
            version: GatewayVersion::parse(prefs::string(&map, "gatewayVersion")),
            spend_custom: prefs::string(&map, "spendURLCustom").into(),
            key_page: prefs::string(&map, "keyPageURL").into(),
            organization: prefs::string(&map, "organization").into(),
            profile_scope: scope.into(),
            permissions: prefs::strings(&map, "profilePermissions").unwrap_or_else(|| vec!["Read spend logs".into()]),
            help_url: prefs::string(&map, "helpURL").into(),
            authorization_url: prefs::string(&map, "authorizationURL").into(),
            token_url: prefs::string(&map, "tokenURL").into(),
            revocation_url: prefs::string(&map, "revocationURL").into(),
            client_id: prefs::string(&map, "clientID").into(),
            tracking_expiry: prefs::number(&map, "trackingExpiry", 0.0),
            tracking_host: prefs::string(&map, "trackingTokenHost").into(),
            auth_error: None,
            pending_verifier: None,
            pending_state: None,
            profile_window: prefs::string(&map, "profileWindow").into(),
            profile_freshness: prefs::string(&map, "profileFreshness").into(),
            profile_source: {
                let source = prefs::string(&map, "profileSource");
                if source.is_empty() { "Entered on this Mac".into() } else { source.into() }
            },
            profile_host: {
                let host = prefs::string(&map, "profileHost");
                if host.is_empty() { LOCAL_PROFILE_HOST.into() } else { host.into() }
            },
            hosted_profile_url: prefs::string(&map, "hostedProfileURL").into(),
            setup_error: None,
            profile_error: None,
            setup_failure: None,
            loading_setup: false,
            setup_host: None,
            approved_host: prefs::string(&map, "approvedSpendHost").into(),
            auth_method: {
                let method = prefs::string(&map, "authMethod");
                if method.is_empty() { "browser".into() } else { method.into() }
            },
            api_key: keychain_get("apiKey").unwrap_or_default(),
            layout: Layout::Compact,
            detail_tab: DetailTab::Overview,
            model_period: DateRange::Month,
            history_view: HistoryView::Requests,
            history_range: DateRange::Last7,
            history_model: "All models".into(),
            history_conversation: "All".into(),
            history_status: StatusFilter::All,
            history_query: String::new(),
            draft_key: String::new(),
            key_error: None,
            replacing_key: false,
            show_connect: false,
            settings_tab: 0,
            daily_draft: String::new(),
            monthly_draft: String::new(),
            threshold_draft: String::new(),
            rate_draft: String::new(),
            cap_draft: String::new(),
            status_title: String::new(),
            status_id: None,
            last_auto: 0,
            settings_window: None,
            history_window: None,
            connect_window: None,
            timer: None,
            generation: 0,
            quota_generation: 0,
            setup_generation: 0,
            page: 1,
            collected: Vec::new(),
            step: None,
            kind: FetchKind::Refresh,
            flight: None,
            daily_body: Vec::new(),
            rollback: None,
            applying: false,
            seeded: false,
            announced_daily: BudgetLevel::Ok,
            announced_monthly: BudgetLevel::Ok,
        };
        if app.refresh_seconds <= 0 {
            app.refresh_seconds = 60;
        }
        app.daily_draft = format_draft(app.daily_budget);
        app.monthly_draft = format_draft(app.monthly_budget);
        app.threshold_draft = format_draft(app.warning_threshold);
        app.rate_draft = format_draft(app.units_per_usd);
        app.drop_placeholder();
        if app.signed_in && app.api_key.is_empty() {
            app.signed_in = false;
        }
        app.rebuild_ledger();
        app
    }

    pub fn persist(&self) {
        prefs::save(&self.snapshot());
    }

    fn snapshot(&self) -> Map<String, Value> {
        let mut map = Map::new();
        map.insert("signedIn".into(), json!(self.signed_in));
        map.insert("menuBarStyle".into(), json!(self.menu_style.key()));
        map.insert("refreshSeconds".into(), json!(self.refresh_seconds));
        map.insert("currencyCode".into(), json!(self.currency));
        map.insert("unitsPerUSD".into(), json!(self.units_per_usd));
        map.insert("dayStart".into(), json!(self.day_start.key()));
        map.insert("appearance".into(), json!(self.appearance.key()));
        map.insert("dailyBudget".into(), json!(self.daily_budget));
        map.insert("monthlyBudget".into(), json!(self.monthly_budget));
        map.insert("warningThreshold".into(), json!(self.warning_threshold));
        map.insert("notifyWhenExceeded".into(), json!(self.notify_over));
        map.insert("notifyAtWarning".into(), json!(self.notify_warning));
        if let Some(snooze) = self.snoozed_until {
            map.insert("snoozedUntil".into(), json!(snooze));
        }
        map.insert("modelCaps".into(), json!(self.model_caps));
        map.insert("gatewayURL".into(), json!(self.gateway_url));
        map.insert("gatewayVersion".into(), json!(self.version.key()));
        map.insert("spendURLCustom".into(), json!(self.spend_custom));
        map.insert("keyPageURL".into(), json!(self.key_page));
        map.insert("organization".into(), json!(self.organization));
        map.insert("profileScope".into(), json!(self.profile_scope));
        map.insert("profilePermissions".into(), json!(self.permissions));
        map.insert("helpURL".into(), json!(self.help_url));
        map.insert("authorizationURL".into(), json!(self.authorization_url));
        map.insert("tokenURL".into(), json!(self.token_url));
        map.insert("revocationURL".into(), json!(self.revocation_url));
        map.insert("clientID".into(), json!(self.client_id));
        map.insert("trackingExpiry".into(), json!(self.tracking_expiry));
        map.insert("trackingTokenHost".into(), json!(self.tracking_host));
        map.insert("profileWindow".into(), json!(self.profile_window));
        map.insert("profileFreshness".into(), json!(self.profile_freshness));
        map.insert("profileSource".into(), json!(self.profile_source));
        map.insert("profileHost".into(), json!(self.profile_host));
        map.insert("hostedProfileURL".into(), json!(self.hosted_profile_url));
        map.insert("approvedSpendHost".into(), json!(self.approved_host));
        map.insert("authMethod".into(), json!(self.auth_method));
        map.insert("enabledSources".into(), json!(self.sources));
        map
    }

    pub fn spend_url(&self) -> String {
        let custom = self.spend_custom.trim();
        if !custom.is_empty() {
            return custom.into();
        }
        gateway::preset_spend_url(&self.gateway_url, self.version)
    }

    pub fn shows_custom_spend(&self) -> bool {
        !self.spend_custom.trim().is_empty()
    }

    pub fn key_approved(&self) -> bool {
        let key = gateway::host_key(&self.spend_url());
        !key.is_empty() && key == self.approved_host
    }

    pub fn gateway_enabled(&self) -> bool {
        self.sources.iter().any(|id| id == "gateway")
    }

    pub fn quota_sources(&self) -> Vec<&'static str> {
        ["codex", "claude", "grok", "cursor"].into_iter().filter(|id| self.sources.iter().any(|saved| saved == id)).collect()
    }

    pub fn source_on(&self, id: &str) -> bool {
        self.sources.iter().any(|saved| saved == id)
    }

    pub fn set_source(&mut self, id: &str, on: bool, cx: &mut coffee::Cx) {
        if on {
            if !self.source_on(id) {
                self.sources.push(id.into());
            }
        } else {
            self.sources.retain(|saved| saved != id);
        }
        self.persist();
        self.reload_quotas(cx);
        self.reload_spend(cx);
    }

    pub fn shows_connect_form(&self) -> bool {
        self.gateway_enabled() && !self.signed_in && self.quota_sources().is_empty()
    }

    pub fn is_member(&self) -> bool {
        self.member.is_some()
    }

    pub fn phase(&self) -> Phase {
        if !self.signed_in {
            return Phase::SignedOut;
        }
        let bare = self.ledger.requests.is_empty() && self.ledger.today_spend == 0.0 && self.ledger.month_spend == 0.0;
        if bare && self.loading {
            return Phase::Loading;
        }
        if bare && self.load_error.is_some() && self.member.is_none() {
            return Phase::Failed;
        }
        if self.member.is_some() {
            return Phase::Live;
        }
        if self.requests_in(DateRange::Today).is_empty() && self.ledger.today_spend == 0.0 {
            return Phase::Empty;
        }
        Phase::Live
    }

    pub fn detail_tabs(&self) -> Vec<DetailTab> {
        if self.is_member() {
            vec![DetailTab::Overview, DetailTab::Models]
        } else {
            vec![DetailTab::Overview, DetailTab::Models, DetailTab::Sessions, DetailTab::Requests]
        }
    }

    pub fn today_fraction(&self) -> f64 {
        fraction(self.ledger.today_spend, self.daily_budget)
    }
    pub fn month_fraction(&self) -> f64 {
        fraction(self.ledger.month_spend, self.monthly_budget)
    }
    pub fn daily_level(&self) -> BudgetLevel {
        model::level(self.ledger.today_spend, self.daily_budget, self.warning_threshold)
    }
    pub fn monthly_level(&self) -> BudgetLevel {
        model::level(self.ledger.month_spend, self.monthly_budget, self.warning_threshold)
    }
    pub fn quota_level(&self, percent: f64) -> BudgetLevel {
        model::level(percent, 100.0, self.warning_threshold)
    }
    pub fn menu_level(&self) -> BudgetLevel {
        let mut worst = if self.gateway_enabled() { self.daily_level() } else { BudgetLevel::Ok };
        for source in self.quota_sources() {
            if let Some(percent) = self.quotas.get(source).and_then(|q| q.percent) {
                worst = model::worse(worst, self.quota_level(percent));
            }
        }
        worst
    }
    pub fn should_alert(&self) -> bool {
        self.gateway_enabled() && self.daily_level() != BudgetLevel::Ok && !self.is_snoozed()
    }
    pub fn is_snoozed(&self) -> bool {
        self.snoozed_until.is_some_and(|until| until > now())
    }

    pub fn display_amount(&self, usd: f64) -> f64 {
        usd * format::rate(&self.currency, self.units_per_usd)
    }
    pub fn money(&self, usd: f64) -> String {
        format::money(self.display_amount(usd), 2, &self.currency)
    }
    pub fn money_compact(&self, usd: f64) -> String {
        format::money_compact(self.display_amount(usd), &self.currency)
    }
    pub fn masked_key(&self) -> String {
        if self.api_key.chars().count() < 4 {
            return "Not set".into();
        }
        let tail: String = self.api_key.chars().rev().take(4).collect::<String>().chars().rev().collect();
        format!("••••••••••••{tail}")
    }

    pub fn spend_clock(&self, stale: bool, live_prefix: &str) -> String {
        let Some(updated) = self.last_updated else { return "Not synchronized yet".into() };
        let clock = crate::clock::clock(updated, false);
        if stale { format!("Stale · {clock}") } else { format!("{live_prefix} {clock}") }
    }

    pub fn spend_host_label(&self) -> String {
        let host = gateway::report_host(&self.spend_url());
        if host == "unknown" { "Not set".into() } else { host }
    }

    pub fn scope_title(&self) -> String {
        match self.profile_scope.as_str() {
            "this user" => "This user".into(),
            "team" => "Team".into(),
            _ => "This key".into(),
        }
    }

    pub fn shows_exchange(&self) -> bool {
        !self.authorization_url.trim().is_empty() || !self.token_url.trim().is_empty() || !self.client_id.trim().is_empty()
    }

    pub fn menu_title(&self) -> String {
        if self.menu_style == MenuStyle::Icon {
            return String::new();
        }
        let mut parts = Vec::new();
        if self.gateway_enabled() {
            if self.last_updated.is_none() {
                parts.push("—".into());
            } else {
                let amount = self.money(self.ledger.today_spend);
                if self.menu_style == MenuStyle::Meter {
                    parts.push(format!("{amount} {}", format::percent(self.today_fraction())));
                } else {
                    parts.push(amount);
                }
            }
        }
        for source in self.quota_sources() {
            let figure = self.quotas.get(source).and_then(|q| q.percent).map(|p| format!("{}%", p.round() as i64)).unwrap_or_else(|| "—".into());
            parts.push(figure);
        }
        parts.join("  ")
    }

    pub fn sync_title(&mut self, cx: &mut coffee::Cx, id: coffee::StatusItemId) {
        let title = self.menu_title();
        if title != self.status_title {
            self.status_title = title.clone();
            cx.set_status_item_title(id, title);
        }
    }

    /// Installs the menu-bar item and the refresh clock. The title is pushed when it changes.
    pub fn arm(&mut self, id: coffee::StatusItemId, cx: &mut coffee::Cx) {
        self.status_id = Some(id);
        self.last_auto = now();
        self.sync_title(cx, id);
        let me = self.me.expect("app entity");
        self.timer = Some(cx.every(Duration::from_secs(1), &me, |app, cx| app.tick(cx)));
        self.refresh(cx);
    }

    fn tick(&mut self, cx: &mut coffee::Cx) {
        if let Some(id) = self.status_id {
            self.sync_title(cx, id);
        }
        let elapsed = now().saturating_sub(self.last_auto);
        if elapsed >= self.refresh_seconds.max(1) {
            self.last_auto = now();
            self.refresh(cx);
        }
    }

    /// The saved key may be sent to the current spend host.
    pub fn allow_host(&mut self, cx: &mut coffee::Cx) {
        self.approved_host = gateway::host_key(&self.spend_url());
        self.load_error = None;
        self.load_failure = None;
        self.persist();
        if self.signed_in && !self.api_key.is_empty() {
            self.reload_spend(cx);
        }
    }

    pub fn note_gateway_edit(&mut self) {
        if self.applying {
            return;
        }
        if self.profile_source != "Entered on this Mac" {
            self.profile_source = "Entered on this Mac".into();
        }
        if self.profile_host != LOCAL_PROFILE_HOST {
            self.profile_host = LOCAL_PROFILE_HOST.into();
        }
        self.persist();
    }

    pub fn set_currency(&mut self, code: &str) {
        if self.currency != code {
            self.currency = code.into();
            self.units_per_usd = 1.0;
            self.rate_draft = "1".into();
        }
        self.persist();
    }

    pub fn set_day_start(&mut self, day: DayStart) {
        self.day_start = day;
        self.rebuild_ledger();
        self.persist();
    }

    pub fn rebuild_ledger(&mut self) {
        let requests = self.ledger.requests.clone();
        self.ledger = if let Some(member) = &self.member {
            Ledger::from_member(member, now(), self.day_start)
        } else {
            Ledger::from_requests(requests, now(), self.day_start)
        };
    }

    pub fn requests_in(&self, range: DateRange) -> Vec<UsageRequest> {
        let start = self.range_start(range);
        let current = now();
        self.ledger.requests.iter().filter(|row| row.time >= start && row.time <= current).cloned().collect()
    }

    fn range_start(&self, range: DateRange) -> i64 {
        let current = now();
        match range {
            DateRange::Today => self.day_start.boundary(current),
            DateRange::Last7 => crate::clock::local_add_days(current, -7),
            DateRange::Last30 => crate::clock::local_add_days(current, -30),
            DateRange::Month => crate::clock::local_month_start(current),
        }
    }

    pub fn model_totals(&self, period: DateRange) -> Vec<ModelTotal> {
        match period {
            DateRange::Today => self.ledger.today_models.clone(),
            DateRange::Month => self.ledger.month_models.clone(),
            DateRange::Last7 | DateRange::Last30 => {
                let owned = self.requests_in(period);
                let refs: Vec<&UsageRequest> = owned.iter().filter(|row| !row.is_error()).collect();
                model::model_totals(&refs)
            }
        }
    }

    pub fn filtered_requests(&self) -> Vec<UsageRequest> {
        let query = self.history_query.trim().to_ascii_lowercase();
        self.requests_in(self.history_range).into_iter().filter(|row| {
            if self.history_view == HistoryView::Errors && !row.is_error() {
                return false;
            }
            if self.history_status == StatusFilter::Errors && !row.is_error() {
                return false;
            }
            if self.history_status == StatusFilter::Success && row.is_error() {
                return false;
            }
            if self.history_model != "All models" && row.model.id != self.history_model {
                return false;
            }
            if self.history_conversation != "All" && row.conversation != self.history_conversation {
                return false;
            }
            if !query.is_empty() {
                let hay = format!("{} {} {}", row.model.id, row.conversation, row.request_id).to_ascii_lowercase();
                if !hay.contains(&query) {
                    return false;
                }
            }
            true
        }).collect()
    }

    pub fn known_models(&self) -> Vec<Model> {
        let mut models: BTreeMap<String, Model> = BTreeMap::new();
        for request in &self.ledger.requests {
            models.insert(request.model.id.clone(), request.model.clone());
        }
        for key in self.model_caps.keys() {
            models.entry(key.clone()).or_insert_with(|| Model::new(key));
        }
        models.into_values().collect()
    }

    pub fn known_conversations(&self) -> Vec<String> {
        let mut names: Vec<String> = self.ledger.requests.iter().filter(|row| row.conversation != "—").map(|row| row.conversation.clone()).collect();
        names.sort();
        names.dedup();
        names
    }

    pub fn snooze(&mut self) {
        self.snoozed_until = Some(self.day_start.adding_days(1, self.day_start.boundary(now())));
        if self.layout == Layout::Alert {
            self.layout = Layout::Compact;
        }
        self.persist();
    }

    pub fn show_drivers(&mut self) {
        self.detail_tab = if self.is_member() { DetailTab::Models } else { DetailTab::Sessions };
        self.model_period = DateRange::Today;
        self.layout = Layout::Detailed;
    }

    pub fn refresh(&mut self, cx: &mut coffee::Cx) {
        self.reload_quotas(cx);
        self.reload_spend(cx);
    }

    pub fn reload_quotas(&mut self, cx: &mut coffee::Cx) {
        let sources = self.quota_sources();
        if sources.is_empty() {
            self.quotas.clear();
            return;
        }
        self.quota_generation += 1;
        let generation = self.quota_generation;
        let me = self.me;
        for source in sources {
            if source == "claude" {
                let reading = quota::read_claude();
                self.store_quota(source, reading);
                continue;
            }
            let Some(me) = me else { continue };
            self.start_quota(source, generation, me, cx);
        }
    }

    fn store_quota(&mut self, source: &str, reading: Quota) {
        if reading.percent.is_none() && !reading.unavailable && self.quotas.get(source).and_then(|q| q.percent).is_some() {
            return;
        }
        self.quotas.insert(source.into(), reading);
        let live = self.quota_sources().into_iter().map(str::to_string).collect::<Vec<_>>();
        self.quotas.retain(|key, _| live.iter().any(|id| id == key));
    }

    fn start_quota(&mut self, source: &'static str, generation: u64, me: Entity<App>, cx: &mut coffee::Cx) {
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from("."));
        let request = match source {
            "codex" => match quota::codex_request(&home) {
                Err(reading) => {
                    self.store_quota(source, reading);
                    return;
                }
                Ok(call) => {
                    let mut req = http::Request::get("https://chatgpt.com/backend-api/wham/usage").header("Authorization", &format!("Bearer {}", call.access)).header("Accept", "application/json").timeout(Duration::from_secs(12));
                    if !call.account.is_empty() {
                        req = req.header("ChatGPT-Account-Id", &call.account);
                    }
                    req
                }
            },
            "grok" => match quota::grok_request() {
                Err(reading) => {
                    self.store_quota(source, reading);
                    return;
                }
                Ok(call) => http::Request::get("https://cli-chat-proxy.grok.com/v1/billing?format=credits")
                    .header("Authorization", &format!("Bearer {}", call.token))
                    .header("Accept", "application/json")
                    .header("x-xai-token-auth", "xai-grok-cli")
                    .header("x-grok-client-version", &call.version)
                    .header("x-grok-client-surface", "grok-build")
                    .header("User-Agent", &format!("xai-grok-workspace/{}", call.version))
                    .timeout(Duration::from_secs(12)),
            },
            "cursor" => match quota::cursor_request() {
                Err(reading) => {
                    self.store_quota(source, reading);
                    return;
                }
                Ok(call) => {
                    let mut req = http::Request::post("https://cursor.com/api/dashboard/get-current-period-usage", b"{}".to_vec())
                        .header("Authorization", &format!("Bearer {}", call.token))
                        .header("Content-Type", "application/json")
                        .header("Accept", "application/json")
                        .timeout(Duration::from_secs(12));
                    if let Some(user) = &call.user {
                        req = req.header("Cookie", &format!("WorkosCursorSessionToken={user}%3A%3A{}", call.token));
                    }
                    req
                }
            },
            _ => return,
        };
        request.send(cx, move |result, cx| {
            me.update(cx, |app, _| {
                if app.quota_generation != generation {
                    return;
                }
                let reading = match result {
                    Ok(response) if response.status == 401 => Quota::missing(match source {
                        "codex" => "Sign in to Codex again",
                        "grok" => "Sign in to Grok again",
                        _ => "Sign in to Cursor again",
                    }),
                    Ok(response) if (200..300).contains(&response.status) => match source {
                        "codex" => quota::parse_codex(&response.body),
                        "grok" => quota::parse_grok(&response.body),
                        _ => quota::parse_cursor(&response.body),
                    },
                    _ => Quota::failed(match source {
                        "codex" => "Couldn't reach Codex",
                        "grok" => "Couldn't reach Grok",
                        _ => "Couldn't reach Cursor",
                    }),
                };
                app.store_quota(source, reading);
            });
        }).detach();
    }

    pub fn reload_spend(&mut self, cx: &mut coffee::Cx) {
        if !self.gateway_enabled() || !self.signed_in || self.api_key.is_empty() {
            return;
        }
        if !self.key_approved() {
            self.load_error = Some(Failure::unapproved().message);
            self.load_failure = Some(Failure::unapproved());
            self.load_notice = None;
            return;
        }
        self.begin_fetch(FetchKind::Refresh, cx);
    }

    pub fn sign_in(&mut self, key: &str, cx: &mut coffee::Cx) -> Option<String> {
        let trimmed = key.trim();
        if trimmed.is_empty() {
            return Some("Enter an API key to continue.".into());
        }
        if let Some(failure) = self.screen_links() {
            return Some(failure.message);
        }
        self.clear_tracking();
        if !keychain_set("apiKey", trimmed) {
            return Some("Couldn’t save the API key to the Keychain.".into());
        }
        self.api_key = trimmed.into();
        self.auth_method = "apiKey".into();
        self.approved_host = gateway::host_key(&self.spend_url());
        self.rollback = Some(Rollback {
            key: String::new(),
            signed_in: false,
            approved: String::new(),
            refresh: None,
            expiry: 0.0,
            host: String::new(),
            scope: self.profile_scope.clone(),
            kind: FetchKind::SignIn,
        });
        self.begin_fetch(FetchKind::SignIn, cx);
        None
    }

    pub fn replace_key(&mut self, key: &str, cx: &mut coffee::Cx) -> Option<String> {
        let trimmed = key.trim();
        if trimmed.is_empty() {
            return Some("Enter an API key to continue.".into());
        }
        if !self.key_approved() {
            return Some(Failure::unapproved().message);
        }
        let previous_refresh = keychain_get("refreshToken");
        let rollback = Rollback {
            key: self.api_key.clone(),
            signed_in: self.signed_in,
            approved: self.approved_host.clone(),
            refresh: previous_refresh.clone(),
            expiry: self.tracking_expiry,
            host: self.tracking_host.clone(),
            scope: self.profile_scope.clone(),
            kind: FetchKind::Replace,
        };
        self.clear_tracking();
        if !keychain_set("apiKey", trimmed) {
            if let Some(refresh) = &previous_refresh {
                let _ = keychain_set("refreshToken", refresh);
            }
            self.tracking_expiry = rollback.expiry;
            self.tracking_host = rollback.host.clone();
            return Some("Couldn’t save the API key to the Keychain.".into());
        }
        self.api_key = trimmed.into();
        self.auth_method = "apiKey".into();
        self.rollback = Some(rollback);
        self.begin_fetch(FetchKind::Replace, cx);
        None
    }

    pub fn sign_out(&mut self, cx: &mut coffee::Cx) {
        let refresh = keychain_get("refreshToken").unwrap_or_default();
        let pin = self.tracking_host.clone();
        let revocation = self.revocation_url.clone();
        self.pending_verifier = None;
        self.pending_state = None;
        self.auth_error = None;
        self.clear_tracking();
        self.signed_in = false;
        self.layout = Layout::Compact;
        self.api_key.clear();
        self.load_error = None;
        self.load_failure = None;
        self.load_notice = None;
        self.member = None;
        self.last_updated = None;
        self.approved_host.clear();
        self.setup_failure = None;
        self.setup_error = None;
        self.setup_host = None;
        self.loading_setup = false;
        self.setup_generation += 1;
        self.loading = false;
        self.generation += 1;
        self.flight = None;
        self.ledger = Ledger::empty(now());
        keychain_delete("session");
        keychain_delete("apiKey");
        self.persist();
        if !refresh.is_empty() && gateway::host_key(&revocation) == pin && !pin.is_empty() {
            if let Some(url) = gateway::parse_https(&revocation).filter(|url| !url.userinfo).map(|url| url.string()) {
                http::Request::post(&url, gateway::revoke_form(&refresh).into_bytes())
                    .header("Content-Type", "application/x-www-form-urlencoded")
                    .timeout(Duration::from_secs(12))
                    .same_origin()
                    .send(cx, |_, _| {})
                    .detach();
            }
        }
    }

    pub fn begin_tracking(&mut self, cx: &mut coffee::Cx) -> Option<String> {
        self.auth_error = None;
        let authorization = self.authorization_url.trim();
        let token = self.token_url.trim();
        let client = self.client_id.trim();
        if authorization.is_empty() || token.is_empty() || client.is_empty() {
            return Some("This gateway needs an operator integration.".into());
        }
        if let Some(failure) = self.screen_links() {
            return Some(failure.message);
        }
        let verifier = gateway::random_token(43);
        let state = gateway::random_token(32);
        let challenge = gateway::code_challenge(&verifier);
        let Some(url) = gateway::authorize_url(authorization, client, &state, &challenge) else {
            return Some("This gateway needs an operator integration.".into());
        };
        if !self.api_key.is_empty() && url.contains(&self.api_key) {
            return Some("The sign-in request contained the API key and was not opened.".into());
        }
        self.pending_verifier = Some(verifier);
        self.pending_state = Some(state);
        cx.open_url(&url);
        None
    }

    pub fn handle_url(&mut self, url: &str, cx: &mut coffee::Cx) {
        let lower = url.to_ascii_lowercase();
        if lower.starts_with("tally://callback") {
            self.complete_tracking(url, cx);
            return;
        }
        if lower.starts_with("tally://connect") {
            self.open_setup_link(url, cx);
        }
    }

    fn complete_tracking(&mut self, url: &str, cx: &mut coffee::Cx) {
        let Some(verifier) = self.pending_verifier.clone() else { return };
        let Some(state) = self.pending_state.clone() else { return };
        let query = url.split_once('?').map(|(_, q)| q).unwrap_or("");
        let items = query_items(query);
        if items.iter().any(|(k, _)| k == "error") {
            self.pending_verifier = None;
            self.pending_state = None;
            self.auth_error = Some("The operator did not issue a tracking key.".into());
            return;
        }
        if items.iter().find(|(k, _)| k == "state").map(|(_, v)| v.as_str()) != Some(state.as_str()) {
            self.pending_verifier = None;
            self.pending_state = None;
            self.auth_error = Some("The sign-in response did not match this request. Start sign-in again.".into());
            return;
        }
        let Some(code) = items.iter().find(|(k, _)| k == "code").map(|(_, v)| v.trim().to_string()).filter(|c| !c.is_empty()) else {
            self.pending_verifier = None;
            self.pending_state = None;
            self.auth_error = Some("The sign-in response did not include a code.".into());
            return;
        };
        let form = gateway::code_form(self.client_id.trim(), &code, &verifier);
        self.pending_verifier = None;
        self.pending_state = None;
        if !self.api_key.is_empty() && (form.contains(&self.api_key) || self.token_url.contains(&self.api_key)) {
            self.auth_error = Some("The sign-in request contained the API key and was not sent.".into());
            return;
        }
        self.rollback = Some(Rollback {
            key: self.api_key.clone(),
            signed_in: self.signed_in,
            approved: self.approved_host.clone(),
            refresh: keychain_get("refreshToken"),
            expiry: self.tracking_expiry,
            host: self.tracking_host.clone(),
            scope: self.profile_scope.clone(),
            kind: FetchKind::SignIn,
        });
        self.post_token(&form, cx);
    }

    fn post_token(&mut self, form: &str, cx: &mut coffee::Cx) {
        let Some(me) = self.me else { return };
        if gateway::screen_link(&self.token_url, "token URL").is_some() {
            self.auth_error = Some(Failure::link("token URL").message);
            return;
        }
        let url = self.token_url.trim().to_string();
        self.generation += 1;
        let generation = self.generation;
        self.step = Some(FetchStep::Token);
        self.kind = FetchKind::SignIn;
        self.loading = true;
        let task = http::Request::post(&url, form.as_bytes().to_vec())
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json")
            .timeout(Duration::from_secs(12))
            .same_origin()
            .send(cx, move |result, cx| {
                me.update(cx, |app, cx| app.on_token(generation, result, cx));
            });
        self.flight = Some(task);
    }

    fn on_token(&mut self, generation: u64, result: Result<http::Response, http::Error>, cx: &mut coffee::Cx) {
        if generation != self.generation {
            return;
        }
        self.flight = None;
        self.step = None;
        let Ok(response) = result else {
            self.loading = false;
            self.auth_error = Some(Failure::unreachable().message);
            self.undo_key();
            return;
        };
        if !(200..300).contains(&response.status) || response.status >= 300 && response.status < 400 {
            self.loading = false;
            self.auth_error = Some(Failure::tracking_rejected().message);
            self.undo_key();
            return;
        }
        match gateway::parse_token(&response.body) {
            Ok(credential) => {
                if !keychain_set("apiKey", &credential.access_token) {
                    self.loading = false;
                    self.auth_error = Some("Couldn’t save the API key to the Keychain.".into());
                    self.undo_key();
                    return;
                }
                self.api_key = credential.access_token;
                self.auth_method = "apiKey".into();
                self.approved_host = gateway::host_key(&self.spend_url());
                if let Some(refresh) = &credential.refresh_token {
                    let _ = keychain_set("refreshToken", refresh);
                }
                self.tracking_expiry = now() as f64 + credential.expires_in;
                self.tracking_host = gateway::host_key(&self.token_url);
                self.profile_scope = credential.scope;
                self.kind = FetchKind::SignIn;
                self.begin_fetch(FetchKind::SignIn, cx);
            }
            Err(failure) => {
                self.loading = false;
                self.auth_error = Some(failure.message);
                self.undo_key();
            }
        }
    }

    pub fn open_key_page(&self, cx: &mut coffee::Cx) -> Option<String> {
        let page = self.key_page.trim();
        if gateway::parse_https(page).is_none() {
            return Some("Enter an https key page URL. A browser login does not connect Tally.".into());
        }
        if gateway::same_destination(page, &self.spend_url()) {
            return Some("The spend URL and the key page must be different.".into());
        }
        if let Some(failure) = gateway::screen_link(page, "key page URL") {
            return Some(failure.message);
        }
        cx.open_url(page);
        None
    }

    pub fn import_profile_bytes(&mut self, bytes: &[u8], source: &str, host: &str, cx: &mut coffee::Cx) -> Option<String> {
        match ConnectionProfile::decode(bytes) {
            Err(failure) => Some(failure.message),
            Ok(profile) => {
                if let Some(failure) = gateway::screen(profile.spend_url(), &profile.key_page_url, &profile.help_url, profile.authorization_url.as_deref().unwrap_or(""), profile.token_url.as_deref().unwrap_or(""), profile.revocation_url.as_deref().unwrap_or("")) {
                    return Some(failure.message);
                }
                self.apply_profile(profile, source, host, cx);
                None
            }
        }
    }

    pub fn open_setup_link(&mut self, link: &str, cx: &mut coffee::Cx) {
        self.setup_generation += 1;
        let generation = self.setup_generation;
        let Some(url) = gateway::profile_url_from_link(link) else {
            self.loading_setup = false;
            self.note_setup(Failure::new("This setup link does not point at an https profile.", "Copy the setup link again from Tally."), None);
            return;
        };
        let host = gateway::report_host(&url);
        self.loading_setup = true;
        self.setup_error = None;
        self.download_profile(url, host, generation, cx);
    }

    pub fn download_hosted(&mut self, cx: &mut coffee::Cx) -> Option<String> {
        let raw = self.hosted_profile_url.trim();
        if gateway::parse_https(raw).is_none() {
            return Some("Enter an https address for the hosted profile.".into());
        }
        self.setup_generation += 1;
        let generation = self.setup_generation;
        let host = gateway::report_host(raw);
        self.loading_setup = true;
        self.download_profile(raw.into(), host, generation, cx);
        None
    }

    fn download_profile(&mut self, url: String, host: String, generation: u64, cx: &mut coffee::Cx) {
        let Some(me) = self.me else { return };
        match crate::host::classify(&gateway::report_host(&url)) {
            crate::host::Verdict::Blocked => {
                self.loading_setup = false;
                self.note_setup(Failure::profile_private(), Some(host));
                return;
            }
            crate::host::Verdict::Unresolved => {
                self.loading_setup = false;
                self.note_setup(Failure::new("Couldn’t resolve the profile host. It was not downloaded.", "Check the profile address and try again."), Some(host));
                return;
            }
            crate::host::Verdict::Allowed => {}
        }
        let task = http::Request::get(&url).header("Accept", "application/json").timeout(Duration::from_secs(12)).same_origin().max_bytes(65_536).send(cx, move |result, cx| {
            me.update(cx, |app, cx| app.on_profile(generation, host, result, cx));
        });
        self.flight = Some(task);
    }

    fn on_profile(&mut self, generation: u64, host: String, result: Result<http::Response, http::Error>, cx: &mut coffee::Cx) {
        if generation != self.setup_generation {
            return;
        }
        self.loading_setup = false;
        self.flight = None;
        let response = match result {
            Ok(response) => response,
            Err(_) => {
                self.note_setup(Failure::profile_unreachable(), Some(host));
                return;
            }
        };
        if (300..400).contains(&response.status) {
            self.note_setup(Failure::profile_redirected(), Some(host));
            return;
        }
        if !(200..300).contains(&response.status) {
            let failure = match response.status {
                401 | 403 => Failure::profile_refused(),
                404 => Failure::profile_missing(),
                _ => Failure::profile_http(response.status),
            };
            self.note_setup(failure, Some(host.clone()));
            return;
        }
        if response.body.len() > 65_536 {
            self.note_setup(Failure::profile_too_large(), Some(host));
            return;
        }
        match self.import_profile_bytes(&response.body, &host, &host, cx) {
            Some(message) => self.note_setup(Failure::new(message, "Choose a profile Tally exported."), Some(host)),
            None => {
                self.setup_failure = None;
                self.setup_error = None;
                self.setup_host = None;
            }
        }
    }

    fn note_setup(&mut self, failure: Failure, host: Option<String>) {
        self.setup_error = Some(failure.message.clone());
        self.setup_failure = Some(failure);
        self.setup_host = host;
    }

    fn apply_profile(&mut self, profile: ConnectionProfile, source: &str, host: &str, cx: &mut coffee::Cx) {
        let spend = profile.spend_url().to_string();
        self.applying = true;
        self.organization = profile.organization;
        self.profile_scope = profile.scope;
        self.permissions = profile.permissions;
        self.help_url = profile.help_url;
        self.authorization_url = profile.authorization_url.unwrap_or_default();
        self.token_url = profile.token_url.unwrap_or_default();
        self.revocation_url = profile.revocation_url.unwrap_or_default();
        self.client_id = profile.client_id.unwrap_or_default();
        let origin = gateway::origin_of(&spend);
        self.profile_window = profile.window;
        self.profile_freshness = profile.freshness;
        self.profile_source = source.into();
        self.profile_host = host.into();
        self.version = GatewayVersion::parse(&profile.adapter);
        if !origin.is_empty() {
            self.gateway_url = origin;
        }
        let preset = gateway::preset_spend_url(&self.gateway_url, self.version);
        self.spend_custom = if spend == preset { String::new() } else { spend };
        self.key_page = profile.key_page_url;
        self.applying = false;
        self.persist();
        if self.signed_in && !self.api_key.is_empty() && !self.key_approved() {
            self.load_error = Some(Failure::unapproved().message);
            self.load_failure = Some(Failure::unapproved());
            self.load_notice = None;
        } else {
            self.reload_spend(cx);
        }
    }

    pub fn export_profile(&self) -> Result<String, String> {
        if let Some(failure) = self.screen_links() {
            return Err(failure.message);
        }
        let host = gateway::report_host(&self.spend_url());
        let name = self.organization.trim();
        let scope = if matches!(self.profile_scope.as_str(), "this key" | "this user" | "team") { self.profile_scope.clone() } else { "this key".into() };
        let profile = ConnectionProfile {
            format: 1,
            organization: if name.is_empty() { host } else { name.into() },
            adapter: self.version.key().into(),
            auth: "apiKey".into(),
            endpoints: vec![gateway::Endpoint { url: self.spend_url(), capability: "spend".into(), credential: "apiKey".into() }],
            key_page_url: self.key_page.trim().into(),
            permissions: if self.permissions.is_empty() { vec!["Read spend logs".into()] } else { self.permissions.clone() },
            help_url: self.help_url.trim().into(),
            scope,
            window: if self.profile_window.is_empty() { "Earlier of this month and 30 days ago".into() } else { self.profile_window.clone() },
            freshness: if self.profile_freshness.is_empty() { format!("{} seconds", self.refresh_seconds) } else { self.profile_freshness.clone() },
            authorization_url: blank(&self.authorization_url),
            token_url: blank(&self.token_url),
            revocation_url: blank(&self.revocation_url),
            client_id: blank(&self.client_id),
        };
        if let Some(failure) = profile.validated() {
            return Err(failure.message);
        }
        let text = serde_json::to_string_pretty(&profile).map_err(|_| "Couldn’t write the profile.".to_string())?;
        if !self.api_key.is_empty() && text.contains(&self.api_key) {
            return Err("The profile contained the API key and was not written.".into());
        }
        Ok(text)
    }

    pub fn copy_report(&self) {
        let failure = self.setup_failure.clone().or_else(|| self.load_failure.clone());
        let host = if self.setup_failure.is_some() { self.setup_host.clone().unwrap_or_else(|| self.profile_host.clone()) } else { self.profile_host.clone() };
        let text = self.report_text(failure.as_ref(), &host);
        coffee::pasteboard::general().set(&[coffee::pasteboard::Item::Text(&text)]);
    }

    fn report_text(&self, failure: Option<&Failure>, host: &str) -> String {
        let shown = if host.is_empty() { LOCAL_PROFILE_HOST } else { host };
        let sentence = if let Some(failure) = failure {
            failure.message.clone()
        } else if self.last_updated.is_none() {
            if self.loading { "Checking the gateway.".into() } else { "Not synchronized yet".into() }
        } else if self.ledger.requests.is_empty() && self.member.is_none() {
            "Available, this key only, no requests in this window.".into()
        } else {
            format!("Available, this key only, since {}.", crate::clock::day_stamp_local(gateway::window_start(now())))
        };
        let waiting = failure.is_some() || self.last_updated.is_none();
        let sync = if let (Some(failure), Some(synced)) = (failure, self.last_updated) {
            format!("{}, then {}", crate::clock::clock(synced, false), failure.message)
        } else if let Some(synced) = self.last_updated {
            crate::clock::clock(synced, false)
        } else {
            "Not synchronized yet".into()
        };
        let scope = match self.scope_title().as_str() {
            "This user" => "this user",
            "Team" => "an authorized team",
            _ => "this key only",
        };
        let mut spend = sentence.clone();
        let mut history = if waiting { sentence.clone() } else { "Available".into() };
        if self.member.is_some() {
            history = "Request history needs an admin key.".into();
            spend = "Available, this key only, member totals.".into();
        }
        let mut lines = vec![
            format!("Host: {}", self.spend_host_label()),
            format!("Profile host: {shown}"),
            format!("Declared scope: {}", self.scope_title()),
            format!("Scope: {scope}"),
            format!("Spend and tokens: {spend}"),
            format!("Models: {}", if waiting { sentence } else { "Available".into() }),
            format!("Request history: {history}"),
            format!("Last synchronization: {sync}"),
        ];
        if let Some(failure) = failure {
            lines.push(format!("Operator: {}", failure.action));
        }
        lines.join("\n")
    }

    fn screen_links(&self) -> Option<Failure> {
        gateway::screen(&self.spend_url(), &self.key_page, &self.help_url, &self.authorization_url, &self.token_url, &self.revocation_url)
    }

    fn clear_tracking(&mut self) {
        self.tracking_expiry = 0.0;
        self.tracking_host.clear();
        keychain_delete("refreshToken");
    }

    fn begin_fetch(&mut self, kind: FetchKind, cx: &mut coffee::Cx) {
        match self.refresh_tracking(cx) {
            Err(message) => {
                if kind != FetchKind::Refresh {
                    self.fail_fetch(kind, message);
                } else {
                    self.loading = false;
                    self.load_error = Some(message.clone());
                    self.load_failure = Some(Failure::new(message, "Sign in again."));
                    self.load_notice = None;
                }
                return;
            }
            Ok(true) => return,
            Ok(false) => {}
        }
        if !self.key_approved() {
            self.load_error = Some(Failure::unapproved().message);
            self.load_failure = Some(Failure::unapproved());
            self.load_notice = None;
            if kind != FetchKind::Refresh {
                self.undo_key();
            }
            return;
        }
        self.generation += 1;
        self.kind = kind;
        self.loading = true;
        self.page = 1;
        self.collected.clear();
        self.step = Some(if self.version == GatewayVersion::Connector { FetchStep::Contract } else { FetchStep::Pages });
        self.send_page(cx);
    }

    /// An expired issued key is refreshed before the next page.
    /// `Ok(false)` means page now. `Ok(true)` means a refresh is in flight, so do not also page.
    fn refresh_tracking(&mut self, cx: &mut coffee::Cx) -> Result<bool, String> {
        if !gateway::is_expired(self.tracking_expiry, now() as f64) {
            return Ok(false);
        }
        let refresh = keychain_get("refreshToken").unwrap_or_default();
        let token_host = gateway::host_key(&self.token_url);
        let client = self.client_id.trim().to_string();
        if refresh.is_empty() || client.is_empty() || token_host.is_empty() || token_host != self.tracking_host {
            return Err("This tracking key expired. Sign in again.".into());
        }
        let form = gateway::refresh_form(&client, &refresh);
        if !self.api_key.is_empty() && form.contains(&self.api_key) {
            return Err("This tracking key expired. Sign in again.".into());
        }
        self.post_token(&form, cx);
        Ok(true)
    }

    fn send_page(&mut self, cx: &mut coffee::Cx) {
        let Some(me) = self.me else { return };
        let spend = self.spend_url();
        if let Some(failure) = self.screen_links() {
            self.fail_fetch(self.kind, failure.message);
            return;
        }
        let url = match gateway::page_url(&spend, self.version, self.page, now()) {
            Some(url) => url,
            None => {
                self.fail_fetch(self.kind, Failure::invalid_url().message);
                return;
            }
        };
        let generation = self.generation;
        let key = self.api_key.clone();
        let task = http::Request::get(&url)
            .header("Authorization", &format!("Bearer {key}"))
            .header("Accept", "application/json")
            .timeout(Duration::from_secs(12))
            .same_origin() // shortcut: Coffee still follows a same-host redirect. Swift cancelled every redirect.
            .send(cx, move |result, cx| {
                me.update(cx, |app, cx| app.on_page(generation, result, cx));
            });
        self.flight = Some(task);
    }

    fn on_page(&mut self, generation: u64, result: Result<http::Response, http::Error>, cx: &mut coffee::Cx) {
        if generation != self.generation {
            return;
        }
        self.flight = None;
        let response = match result {
            Ok(response) => response,
            Err(_) => {
                self.fail_fetch(self.kind, Failure::unreachable().message);
                return;
            }
        };
        if (300..400).contains(&response.status) {
            self.fail_fetch(self.kind, Failure::redirected().message);
            return;
        }
        if !(200..300).contains(&response.status) {
            if self.collected.is_empty() && gateway::role_refusal(&response.body) {
                self.step = Some(FetchStep::MemberDaily);
                self.send_member("/user/daily_spend", cx);
                return;
            }
            self.fail_fetch(self.kind, Failure::http(response.status).message);
            return;
        }
        if self.step == Some(FetchStep::Contract) {
            match gateway::contract_rows(&response.body) {
                Ok(rows) => self.finish_rows(rows, false, cx),
                Err(failure) => self.fail_fetch(self.kind, failure.message),
            }
            return;
        }
        match gateway::classify(&response.body) {
            gateway::Body::LoginPage => self.fail_fetch(self.kind, Failure::login_page().message),
            gateway::Body::DailyTotals => self.fail_fetch(self.kind, Failure::daily_totals().message),
            gateway::Body::Unsupported => self.fail_fetch(self.kind, Failure::unsupported().message),
            gateway::Body::Rows(rows) => self.finish_rows(rows, false, cx),
            gateway::Body::Page(rows, pages) => {
                let empty = rows.is_empty();
                self.collected.extend(rows);
                let paged = self.version == GatewayVersion::V11062;
                if !paged || empty || self.page as i64 >= pages {
                    let collected = std::mem::take(&mut self.collected);
                    self.finish_rows(collected, false, cx);
                } else if self.page == 10 && pages > 10 {
                    let collected = std::mem::take(&mut self.collected);
                    self.finish_rows(collected, true, cx);
                } else {
                    self.page += 1;
                    self.send_page(cx);
                }
            }
        }
    }

    fn send_member(&mut self, path: &str, cx: &mut coffee::Cx) {
        let Some(me) = self.me else { return };
        let Some(url) = gateway::member_url(&self.spend_url(), path) else {
            self.fail_fetch(self.kind, Failure::member_route().message);
            return;
        };
        if gateway::same_destination(&url, &self.key_page) {
            self.fail_fetch(self.kind, Failure::same_destination().message);
            return;
        }
        if let Some(failure) = gateway::screen(&url, &self.key_page, "", "", "", "") {
            self.fail_fetch(self.kind, failure.message);
            return;
        }
        let generation = self.generation;
        let key = self.api_key.clone();
        let daily = path.ends_with("daily_spend");
        let task = http::Request::get(&url)
            .header("Authorization", &format!("Bearer {key}"))
            .header("Accept", "application/json")
            .timeout(Duration::from_secs(12))
            .same_origin()
            .send(cx, move |result, cx| {
                me.update(cx, |app, cx| app.on_member(generation, daily, result, cx));
            });
        self.flight = Some(task);
    }

    fn on_member(&mut self, generation: u64, daily: bool, result: Result<http::Response, http::Error>, cx: &mut coffee::Cx) {
        if generation != self.generation {
            return;
        }
        self.flight = None;
        let Ok(response) = result else {
            self.fail_fetch(self.kind, Failure::unreachable().message);
            return;
        };
        if (300..400).contains(&response.status) {
            self.fail_fetch(self.kind, Failure::redirected().message);
            return;
        }
        if !(200..300).contains(&response.status) {
            self.fail_fetch(self.kind, Failure::http(response.status).message);
            return;
        }
        if daily {
            if let Some(member) = gateway::member_spend(&response.body, None) {
                self.finish_member(member, cx);
                return;
            }
            if gateway::daily_needs_key_info(&response.body) {
                self.daily_body = response.body;
                self.step = Some(FetchStep::MemberInfo);
                self.send_member("/key/info", cx);
                return;
            }
            self.fail_fetch(self.kind, Failure::member_route().message);
            return;
        }
        match gateway::member_spend(&self.daily_body, Some(&response.body)) {
            Some(member) => self.finish_member(member, cx),
            None => self.fail_fetch(self.kind, Failure::member_route().message),
        }
    }

    fn finish_rows(&mut self, rows: Vec<Map<String, Value>>, truncated_page: bool, _cx: &mut coffee::Cx) {
        let mut read = gateway::finish(rows, now(), self.version);
        if truncated_page {
            read.truncated = true;
        }
        self.accept(read);
    }

    fn finish_member(&mut self, member: MemberSpend, _cx: &mut coffee::Cx) {
        self.accept(gateway::Read { requests: Vec::new(), truncated: false, member: Some(member) });
    }

    fn accept(&mut self, read: gateway::Read) {
        let kind = self.kind;
        self.loading = false;
        self.step = None;
        if read.member.is_none() {
            self.ledger.requests = read.requests;
        }
        self.member = read.member;
        if self.member.is_some() {
            if !self.detail_tabs().contains(&self.detail_tab) {
                self.detail_tab = DetailTab::Overview;
            }
            if !DateRange::member_chips().contains(&self.model_period) {
                self.model_period = DateRange::Month;
            }
        }
        self.rebuild_ledger();
        self.last_updated = Some(now());
        self.load_error = None;
        self.load_failure = None;
        self.setup_failure = None;
        self.setup_error = None;
        self.setup_host = None;
        self.load_notice = if self.member.is_some() {
            Some(gateway::MEMBER_NOTICE.into())
        } else if read.truncated {
            Some(gateway::TRUNCATION_NOTICE.into())
        } else {
            None
        };
        if self.seeded {
            self.consider_levels();
        } else {
            self.announced_daily = self.daily_level();
            self.announced_monthly = self.monthly_level();
            self.seeded = true;
        }
        if kind != FetchKind::Refresh {
            self.signed_in = true;
            self.layout = Layout::Compact;
            self.detail_tab = DetailTab::Overview;
            self.show_connect = false;
            self.replacing_key = false;
            self.draft_key.clear();
            self.key_error = None;
            self.rollback = None;
        }
        self.persist();
    }

    fn fail_fetch(&mut self, kind: FetchKind, message: String) {
        self.loading = false;
        self.step = None;
        self.flight = None;
        if kind == FetchKind::Refresh {
            self.load_error = Some(message.clone());
            self.load_failure = Some(Failure::new(message, "Confirm the spend URL and that this key can read spend logs."));
            self.load_notice = None;
            return;
        }
        self.undo_key();
        self.load_error = None;
        self.load_failure = None;
        self.key_error = Some(message.clone());
        self.auth_error = Some(message);
    }

    fn undo_key(&mut self) {
        let Some(rollback) = self.rollback.take() else {
            if self.kind == FetchKind::SignIn {
                self.api_key.clear();
                self.approved_host.clear();
                keychain_delete("apiKey");
                self.signed_in = false;
            }
            return;
        };
        if rollback.kind == FetchKind::SignIn && rollback.key.is_empty() {
            self.api_key.clear();
            self.approved_host.clear();
            self.signed_in = false;
            keychain_delete("apiKey");
        } else {
            self.api_key = rollback.key.clone();
            self.approved_host = rollback.approved;
            self.signed_in = rollback.signed_in;
            if rollback.key.is_empty() {
                keychain_delete("apiKey");
            } else {
                let _ = keychain_set("apiKey", &rollback.key);
            }
        }
        if let Some(refresh) = &rollback.refresh {
            let _ = keychain_set("refreshToken", refresh);
        }
        self.tracking_expiry = rollback.expiry;
        self.tracking_host = rollback.host;
        self.profile_scope = rollback.scope;
        self.persist();
    }

    fn consider_levels(&mut self) {
        // shortcut: the in-panel banner is the alert. A system notification needs UserNotifications, which Coffee does not wrap.
        self.announced_daily = self.daily_level();
        self.announced_monthly = self.monthly_level();
    }

    fn drop_placeholder(&mut self) {
        if self.signed_in || !self.api_key.is_empty() {
            return;
        }
        let urls = [&self.gateway_url, &self.spend_url(), &self.key_page, &self.help_url, &self.authorization_url, &self.token_url, &self.revocation_url];
        let trimmed: Vec<&str> = urls.iter().map(|u| u.trim()).collect();
        if !trimmed.iter().any(|url| is_placeholder(url)) {
            return;
        }
        if !trimmed.iter().all(|url| url.is_empty() || is_placeholder(url)) {
            return;
        }
        self.applying = true;
        self.gateway_url.clear();
        self.spend_custom.clear();
        self.key_page.clear();
        self.help_url.clear();
        self.authorization_url.clear();
        self.token_url.clear();
        self.revocation_url.clear();
        self.client_id.clear();
        self.organization.clear();
        self.profile_window.clear();
        self.profile_freshness.clear();
        self.profile_source = "Entered on this Mac".into();
        self.profile_host = LOCAL_PROFILE_HOST.into();
        self.applying = false;
    }
}

fn is_placeholder(raw: &str) -> bool {
    let host = gateway::report_host(raw);
    host == "example.com" || host == "gateway.example.com"
}

fn fraction(spent: f64, budget: f64) -> f64 {
    if budget <= 0.0 { 0.0 } else { spent / budget }
}

fn blank(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() { None } else { Some(trimmed.into()) }
}

fn format_draft(value: f64) -> String {
    if value.fract() == 0.0 { format!("{}", value as i64) } else { format!("{value}") }
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn query_items(query: &str) -> Vec<(String, String)> {
    query.split('&').filter_map(|pair| {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if key.is_empty() { None } else { Some((percent_decode(key), percent_decode(value))) }
    }).collect()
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
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// shortcut: Coffee's keychain item uses the default accessibility. Updating a key the Swift app saved keeps that item's ThisDeviceOnly flag.
fn keychain_get(account: &str) -> Option<String> {
    let bytes = coffee::keychain::get(SERVICE, account).ok()??;
    String::from_utf8(bytes).ok()
}

fn keychain_set(account: &str, value: &str) -> bool {
    coffee::keychain::set(SERVICE, account, value.as_bytes()).is_ok()
}

fn keychain_delete(account: &str) {
    let _ = coffee::keychain::delete(SERVICE, account);
}
