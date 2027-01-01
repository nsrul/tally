//! Tally's screens. Colors and layout follow the Swift app. Coffee only supplies the toolkit.
//! shortcut: one menu-bar symbol. Per-source icons and the 32pt meter stay in the title text.

use crate::clock;
use crate::format::{self, CURRENCIES};
use crate::gateway::{self, Failure, GatewayVersion};
use crate::model::{self, BudgetLevel, DayStart, UsageRequest};
use crate::store::{
    Appearance, App, DateRange, DetailTab, HistoryView, Layout, MenuStyle, Phase as Screen, StatusFilter,
};
use coffee::*;

const SOURCES: [&str; 5] = ["gateway", "codex", "claude", "grok", "cursor"];
const REFRESH_LABELS: [&str; 4] = ["Every 15 seconds", "Every 30 seconds", "Every 60 seconds", "Every 5 minutes"];
const REFRESH_SECS: [i64; 4] = [15, 30, 60, 300];
const SCOPES: [&str; 3] = ["this key", "this user", "team"];
const SCOPE_TITLES: [&str; 3] = ["This key", "This user", "Team"];

struct Paint {
    window: Color,
    card: Color,
    text: Color,
    secondary: Color,
    accent: Color,
    warning: Color,
    green: Color,
    red: Color,
    line: Color,
}

fn paint(dark: bool) -> Paint {
    if dark {
        Paint {
            window: rgb(0x1E1E1E),
            card: rgb(0x2C2C2E),
            text: rgb(0xFFFFFF),
            secondary: rgb(0x98989D),
            accent: rgb(0x409CFF),
            warning: rgb(0xFF9F0A),
            green: rgb(0x30D158),
            red: rgb(0xFF453A),
            line: rgb(0x3A3A3C),
        }
    } else {
        Paint {
            window: rgb(0xF5F5F5),
            card: rgb(0xFFFFFF),
            text: rgb(0x1C1C1E),
            secondary: rgb(0x757575),
            accent: rgb(0x0066D6),
            warning: rgb(0xB45000),
            green: rgb(0x148232),
            red: rgb(0xFF3B30),
            line: rgb(0xE5E5EA),
        }
    }
}

fn level_color(level: BudgetLevel, p: &Paint) -> Color {
    match level {
        BudgetLevel::Ok => p.green,
        BudgetLevel::Warning => p.warning,
        BudgetLevel::Over => p.red,
    }
}

fn section(label: &str, p: &Paint) -> Node {
    text(label.to_uppercase()).size(11).bold().tracking(0.4).color(p.secondary)
}

fn caption(value: impl std::fmt::Display, p: &Paint) -> Node {
    text(value).size(11).color(p.secondary).w_full().lines(4)
}

fn body(value: impl std::fmt::Display, p: &Paint) -> Node {
    text(value).size(13).color(p.text)
}

fn card(p: &Paint, inner: Node) -> Node {
    col().w_full().p(12).gap(8).bg(p.card).rounded(10).child(inner)
}

fn bar(fraction: f64, tint: Color, track: Color, height: f32) -> Node {
    let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) as f32 } else { 0.0 };
    let track_row = row().w_full().h(height).rounded_full().bg(track);
    if f > 0.0 { track_row.child(row().h(height).w_frac(f).rounded_full().bg(tint)) } else { track_row }
}

/// The menu panel follows the light dashboard. Settings and history still follow Appearance.
fn panel_paint() -> Paint {
    Paint {
        window: rgb(0xF6F7F9),
        card: rgb(0xFFFFFF),
        text: rgb(0x1C1C1E),
        secondary: rgb(0x8E8E93),
        accent: rgb(0x007AFF),
        warning: rgb(0xB45000),
        green: rgb(0x148232),
        red: rgb(0xFF3B30),
        line: rgb(0xE6E6EB),
    }
}

fn dot(color: Color) -> Node {
    row().w(6).h(6).rounded_full().bg(color)
}

fn member_badge(p: &Paint) -> Node {
    text("Member").size(10).bold().color(p.secondary).px(5).py(1).rounded_full().bg(p.text.alpha(0.07))
        .label("Member key. Totals only. Request history needs an admin key.")
}

fn source_title(id: &str) -> &'static str {
    match id {
        "gateway" => "Gateway",
        "codex" => "Codex",
        "claude" => "Claude",
        "grok" => "Grok",
        "cursor" => "Cursor",
        _ => "Source",
    }
}

fn unapproved(app: &App) -> bool {
    app.load_failure.as_ref().is_some_and(|f| f.message == Failure::unapproved().message)
}

fn shown_number(app: &App, usd: f64) -> String {
    let shown = app.display_amount(usd);
    if shown.fract() == 0.0 { format!("{}", shown as i64) } else { format!("{shown:.2}") }
}

fn usd_from_shown(app: &App, text: &str) -> Option<f64> {
    let shown: f64 = text.trim().parse().ok()?;
    if !shown.is_finite() || shown < 0.0 { return None; }
    let rate = format::rate(&app.currency, app.units_per_usd);
    Some(if rate == 0.0 { shown } else { shown / rate })
}

fn reload_if_ready(app: &mut App, cx: &mut Cx) {
    let spend = app.spend_url();
    if app.signed_in && !app.api_key.is_empty() && spend.starts_with("https://") && gateway::screen_link(&spend, "spend URL").is_none() {
        app.reload_spend(cx);
    }
}

fn commit_link(app: &mut App, field: &str, value: &str, cx: &mut Cx) {
    let value = value.trim().to_string();
    match field {
        "gateway" => app.gateway_url = value,
        "spend" => {
            let preset = gateway::preset_spend_url(&app.gateway_url, app.version);
            app.spend_custom = if value == preset { String::new() } else { value };
        }
        "key" => app.key_page = value,
        "help" => app.help_url = value,
        "auth" => app.authorization_url = value,
        "token" => app.token_url = value,
        "revoke" => app.revocation_url = value,
        "client" => app.client_id = value,
        "org" => app.organization = value,
        "hosted" => app.hosted_profile_url = value,
        _ => {}
    }
    app.note_gateway_edit();
    if matches!(field, "gateway" | "spend" | "key" | "help" | "auth" | "token" | "revoke") {
        reload_if_ready(app, cx);
    }
}

trait Holds {
    fn app(&self) -> Entity<App>;
}

fn field_commit<V: Holds + 'static>(key: &str, value: &str, field: &'static str) -> Node {
    native::field(value).key(key).on_change(move |this: &mut V, e, cx| {
        let text = e.text.to_string();
        this.app().update(cx, |a, cx| commit_link(a, field, &text, cx));
    })
}

fn notice(value: &Option<String>, p: &Paint) -> Node {
    match value {
        Some(message) if !message.is_empty() => caption(message, p).color(p.text),
        _ => col(),
    }
}

fn sign_in_form<V: Holds + 'static>(app: &App, p: &Paint, dismiss: bool, width: f32) -> Node {
    let versions: Vec<String> = GatewayVersion::all().iter().map(|v| v.title()).collect();
    let version_refs: Vec<&str> = versions.iter().map(String::as_str).collect();
    let version_index = GatewayVersion::all().iter().position(|v| *v == app.version).unwrap_or(0);
    let gateway_set = !app.gateway_url.trim().is_empty();
    let connect_label = if app.loading { "Checking…" } else { "Connect" };
    let import_label = if app.loading_setup { "Importing…" } else { "Import profile…" };
    let mut form = col().w(width).p(16).gap(10);
    form = form.child(title_row(p, if dismiss {
        text("Close").size(13).color(p.accent).on_click(|this: &mut V, _, cx| {
            this.app().update(cx, |a, _| a.show_connect = false);
        })
    } else {
        col()
    }));
    let mut fields = col().w_full().gap(8)
        .child(section(if app.organization.is_empty() { "Gateway" } else { &app.organization }, p))
        .child(field_commit::<V>("sign-gateway", &app.gateway_url, "gateway"))
        .child(native::popup(&version_refs, version_index).key("sign-version").on_change(|this: &mut V, e, cx| {
            let index = e.value as usize;
            this.app().update(cx, |a, cx| {
                if let Some(version) = GatewayVersion::all().get(index).copied() {
                    a.version = version;
                    a.note_gateway_edit();
                    reload_if_ready(a, cx);
                }
            });
        }));
    if app.shows_custom_spend() {
        fields = fields.child(section("Spend logs", p)).child(field_commit::<V>("sign-spend", &app.spend_url(), "spend"));
    }
    fields = fields
        .child(section("Key page", p))
        .child(field_commit::<V>("sign-key-page", &app.key_page, "key"))
        .child(section("API key", p))
        .child(native::secure_field(&app.draft_key).key("sign-key").on_change(|this: &mut V, e, cx| {
            let text = e.text.to_string();
            this.app().update(cx, |a, _| a.draft_key = text);
        }))
        .child(notice(&app.key_error, p))
        .child(notice(&app.profile_error, p))
        .child(notice(&app.setup_error, p))
        .child(notice(&app.auth_error, p));
    if app.setup_failure.is_some() {
        fields = fields.child(native::button("Copy report").on_change(|this: &mut V, _, cx| {
            this.app().update(cx, |a, _| a.copy_report());
        }));
    }
    form = form.child(card(p, fields));
    let connect = if gateway_set { native::default_button(connect_label) } else { native::button(connect_label) };
    form = form.child(connect.key("sign-connect").w_full().enabled(!app.loading).on_change(|this: &mut V, _, cx| {
        this.app().update(cx, |a, cx| {
            let key = a.draft_key.clone();
            a.key_error = a.sign_in(&key, cx);
        });
    }));
    if app.shows_exchange() {
        let label = if app.loading { "Checking…" } else { "Sign in" };
        form = form.child(native::button(label).key("sign-exchange").w_full().enabled(!app.loading).on_change(|this: &mut V, _, cx| {
            this.app().update(cx, |a, cx| a.auth_error = a.begin_tracking(cx));
        }));
    }
    form = form.child(native::button("Open key page").key("sign-open-key").w_full().on_change(|this: &mut V, _, cx| {
        this.app().update(cx, |a, cx| a.key_error = a.open_key_page(cx));
    }));
    let import = if gateway_set { native::button(import_label) } else { native::default_button(import_label) };
    form.child(import.key("sign-import").w_full().enabled(!app.loading_setup).on_change(|_: &mut V, _, cx| {
        let me = cx.entity::<V>();
        cx.open_panel(OpenPanel::files().types(&["json"]), &me, |this, e, cx| {
            let Some(path) = e.paths.first().cloned() else { return };
            let bytes = std::fs::read(&path).unwrap_or_default();
            this.app().update(cx, |a, cx| {
                a.profile_error = if bytes.is_empty() && std::fs::metadata(&path).is_err() {
                    Some("Couldn’t read that file.".into())
                } else {
                    a.import_profile_bytes(&bytes, "Imported file", "This Mac", cx)
                };
            });
        });
    }))
}

fn title_row(p: &Paint, trailing: Node) -> Node {
    row().w_full().items_center().gap(8)
        .child(text("Tally").size(13).bold().color(p.text))
        .child(spacer())
        .child(trailing)
}

fn header_tools(app: &App, p: &Paint, detailed: bool, refresh: bool) -> Node {
    let mut tools = row().items_center().gap(6);
    if app.load_error.is_none() && app.signed_in {
        tools = tools.child(dot(p.green));
    }
    tools = tools.child(text(app.spend_clock(app.load_error.is_some(), "Live ·")).size(11).color(p.secondary).truncate());
    if app.is_member() {
        tools = tools.child(member_badge(p));
    }
    let symbol_name = if detailed { "chevron.up" } else { "chevron.down" };
    let label = if detailed { "Show less" } else { "Show details" };
    tools = tools.child(
        row().w(22).h(22).items_center().justify_center().child(symbol(symbol_name).w(11).h(11)).label(label)
            .on_click(move |this: &mut Panel, _, cx| {
                this.app.update(cx, |a, _| {
                    a.layout = if detailed { Layout::Compact } else { Layout::Detailed };
                });
            }),
    );
    if refresh {
        tools = tools.child(
            row().w(22).h(22).items_center().justify_center().rounded_full().border(1, p.line)
                .child(symbol("arrow.clockwise").w(11).h(11)).label("Refresh")
                .on_click(|this: &mut Panel, _, cx| this.app.update(cx, |a, cx| a.refresh(cx))),
        );
    }
    tools.child(
        row().w(22).h(22).items_center().justify_center().child(symbol("gearshape").w(12).h(12)).label("Settings")
            .on_click(|this: &mut Panel, _, cx| this.app.update(cx, |a, cx| open_settings(a, cx))),
    )
}

fn popover_notice(app: &App, p: &Paint) -> Node {
    if let Some(message) = &app.load_error {
        let action = if unapproved(app) {
            text("Allow").size(11).bold().color(p.accent).on_click(|this: &mut Panel, _, cx| {
                this.app.update(cx, |a, cx| a.allow_host(cx));
            })
        } else {
            text("Retry").size(11).bold().color(p.accent).on_click(|this: &mut Panel, _, cx| {
                this.app.update(cx, |a, cx| a.reload_spend(cx));
            })
        };
        row().w_full().items_center().gap(6)
            .child(symbol("exclamationmark.triangle.fill").w(11).h(11).color(p.warning))
            .child(text(message).size(11).color(p.text).w_full().lines(2))
            .child(action)
    } else if let Some(notice) = &app.load_notice {
        if !app.is_member() && !notice.is_empty() { caption(notice, p) } else { col() }
    } else {
        col()
    }
}

fn spend_card(app: &App, p: &Paint, today: bool) -> Node {
    let (title, usd, fraction, budget) = if today {
        ("Today", app.ledger.today_spend, app.today_fraction(), app.daily_budget)
    } else {
        ("This month", app.ledger.month_spend, app.month_fraction(), app.monthly_budget)
    };
    let period = if today { "daily" } else { "monthly" };
    let tint = if today { p.accent } else { p.text };
    let mut inner = col().w_full().gap(6)
        .child(row().w_full().items_center()
            .child(section(title, p))
            .child(spacer())
            .child(text(format::percent(fraction)).size(12).color(p.secondary)))
        .child(text(app.money(usd)).size(32).bold().color(p.text))
        .child(text(format!("of {} {period} budget", app.money(budget))).size(13).color(p.secondary))
        .child(bar(fraction, tint, p.line, 6.0));
    if !today {
        inner = inner.child(text(format!(
            "Projected {} by {}",
            app.money_compact(app.ledger.projected_month_end),
            clock::day_month(app.ledger.projection_date)
        )).size(12).color(p.secondary));
    }
    col().w_full().p(14).gap(8).bg(p.card).rounded(12).child(inner)
}

fn subscriptions(app: &App, p: &Paint) -> Node {
    let sources = app.quota_sources();
    if sources.is_empty() {
        return col();
    }
    let mut rows = col().w_full().gap(8).child(section("Subscriptions", p));
    for source in sources {
        let reading = app.quotas.get(source);
        let percent = reading.and_then(|q| q.percent);
        let label = percent.map(|n| format!("{}%", n.round() as i64)).unwrap_or_else(|| "—".into());
        let mut row = col().w_full().gap(3)
            .child(row().w_full().items_center().justify_between()
                .child(body(source_title(source), p).truncate())
                .child(text(label).size(13).mono().color(p.text)));
        if let Some(percent) = percent {
            let level = app.quota_level(percent);
            row = row.child(bar(percent / 100.0, level_color(level, p), p.line, 4.0));
        }
        let detail = reading.map(|q| q.detail.as_str()).unwrap_or("Loading…");
        rows = rows.child(row.child(caption(detail, p).lines(2)));
    }
    rows
}

fn top_models(app: &App, p: &Paint) -> Node {
    if app.ledger.today_models.is_empty() {
        return col();
    }
    let mut rows = col().w_full().gap(10).child(row().w_full().items_center()
        .child(section("Top models today", p))
        .child(spacer())
        .child(text("See all").size(13).color(p.accent).on_click(|this: &mut Panel, _, cx| {
            this.app.update(cx, |a, _| {
                a.detail_tab = DetailTab::Models;
                a.layout = Layout::Detailed;
            });
        })));
    let today = app.ledger.today_spend.max(0.01);
    for total in app.ledger.today_models.iter().take(3) {
        rows = rows.child(col().w_full().gap(4)
            .child(row().w_full().items_center().gap(8)
                .child(dot(rgb(total.model.color())))
                .child(body(&total.model.id, p).truncate().w_full())
                .child(text(app.money(total.cost)).size(13).color(p.text)))
            .child(row().w_full().pl(14).child(bar(total.cost / today, rgb(total.model.color()), p.line, 3.0))));
    }
    rows
}

fn dashboard_header(app: &App, p: &Paint) -> Node {
    let updated = match app.last_updated {
        Some(ts) if app.load_error.is_some() => format!("Stale · {}", clock::clock(ts, false)),
        Some(ts) => format!("Updated {}", clock::clock(ts, false)),
        None => "Not connected".into(),
    };
    row().w_full().items_center().gap(8)
        .child(text("Tally").size(16).bold().color(p.text))
        .child(spacer())
        .child(text(updated).size(12).color(p.secondary))
        .child(row().w(22).h(22).items_center().justify_center()
            .child(symbol("arrow.clockwise").w(13).h(13).color(p.secondary))
            .label("Refresh")
            .on_click(|this: &mut Panel, _, cx| this.app.update(cx, |a, cx| a.refresh(cx))))
}

fn footer_button(label: &str, fg: Color, bg: Color, border: Option<Color>) -> Node {
    let mut node = row().h(34).px(12).items_center().justify_center().rounded(8).bg(bg)
        .child(text(label).size(13).bold().color(fg));
    if let Some(color) = border {
        node = node.border(1, color);
    }
    node
}

fn dashboard_footer(p: &Paint, connect: bool) -> Node {
    let primary = if connect {
        footer_button("Connect", rgb(0xFFFFFF), p.accent, None).grow().on_click(|this: &mut Panel, _, cx| {
            this.app.update(cx, |a, _| a.show_connect = true);
        })
    } else {
        footer_button("Open Dashboard", rgb(0xFFFFFF), p.accent, None).grow().on_click(|this: &mut Panel, _, cx| {
            this.app.update(cx, |a, cx| open_history(a, cx));
        })
    };
    row().w_full().gap(8).items_center()
        .child(primary)
        .child(footer_button("Refresh", p.text, p.card, Some(p.line)).on_click(|this: &mut Panel, _, cx| {
            this.app.update(cx, |a, cx| a.refresh(cx));
        }))
        .child(row().w(34).h(34).rounded_full().bg(p.card).border(1, p.line).items_center().justify_center()
            .child(symbol("ellipsis").w(14).h(14).color(p.text))
            .label("Settings")
            .on_click(|this: &mut Panel, _, cx| this.app.update(cx, |a, cx| open_settings(a, cx))))
}

fn compact(app: &App, p: &Paint, offer_connect: bool) -> Node {
    let show_spend = app.gateway_enabled();
    let mut column = col().w(320).p(16).gap(12)
        .child(dashboard_header(app, p))
        .child(popover_notice(app, p));
    if show_spend {
        column = column.child(spend_card(app, p, true)).child(spend_card(app, p, false));
    }
    column = column.child(subscriptions(app, p));
    if !app.gateway_enabled() && app.quota_sources().is_empty() {
        column = column.child(caption("Turn on a source in Settings to show it here.", p));
    }
    if show_spend {
        column = column.child(top_models(app, p));
    }
    if app.is_member() {
        column
    } else {
        column.child(dashboard_footer(p, offer_connect || !app.signed_in))
    }
}

fn banner(app: &App, p: &Paint) -> Node {
    let level = app.daily_level();
    let tint = level_color(level, p);
    let message = if level == BudgetLevel::Over {
        let over = (app.ledger.today_spend - app.daily_budget).max(0.0);
        format!(
            "{} spent — {} over the {} limit. Requests are not blocked.",
            app.money(app.ledger.today_spend),
            app.money(over),
            app.money(app.daily_budget)
        )
    } else {
        format!(
            "{} of {} used. At the current rate you reach the limit.",
            app.money(app.ledger.today_spend),
            app.money(app.daily_budget)
        )
    };
    row().w_full().gap(8).p(10).rounded(10).bg(tint.alpha(0.12))
        .child(symbol("exclamationmark.circle.fill").w(16).h(16).color(tint))
        .child(col().w_full().gap(2)
            .child(text(if level == BudgetLevel::Over { "Daily budget exceeded" } else { "Approaching daily budget" }).size(13).bold().color(p.text))
            .child(caption(message, p)))
}

fn alert(app: &App, p: &Paint) -> Node {
    let driver = &app.ledger.top_driver;
    col().w(320).p(16).gap(10)
        .child(title_row(p, header_tools(app, p, true, false)))
        .child(popover_notice(app, p))
        .child(banner(app, p))
        .child(spend_card(app, p, true))
        .child(spend_card(app, p, false))
        .child(subscriptions(app, p))
        .child(col().w_full().gap(6).px(4)
            .child(section("Top drivers now", p))
            .child(row().w_full().justify_between()
                .child(body(&driver.name, p).bold())
                .child(text(app.money(driver.cost)).size(13).bold().mono().color(p.text))))
        .child(row().w_full().gap(8)
            .child(native::default_button(if app.is_member() { "View models" } else { "View cost drivers" }).on_change(|this: &mut Panel, _, cx| {
                this.app.update(cx, |a, _| a.show_drivers());
            }))
            .child(native::button("Snooze today").on_change(|this: &mut Panel, _, cx| {
                this.app.update(cx, |a, _| a.snooze());
            })))
}

fn tabs(app: &App, p: &Paint) -> Node {
    let mut line = row().w_full().gap(2).p(3).rounded(8).bg(p.text.alpha(0.06));
    for tab in app.detail_tabs() {
        let on = tab == app.detail_tab;
        line = line.child(
            text(tab.title()).size(11).color(if on { p.text } else { p.secondary }).w_full().text_center().py(5).rounded(6)
                .bg(if on { p.accent.alpha(0.18) } else { Color::TRANSPARENT })
                .on_click(move |this: &mut Panel, _, cx| this.app.update(cx, |a, _| a.detail_tab = tab)),
        );
    }
    line
}

fn chips(p: &Paint, selected: DateRange, member: bool, on_panel: bool) -> Node {
    let choices = if member { DateRange::member_chips().to_vec() } else { DateRange::chips().to_vec() };
    let mut line = row().gap(6);
    for choice in choices {
        let on = choice == selected;
        let node = text(choice.chip()).size(11).color(if on { p.text } else { p.secondary }).px(8).py(4).rounded_full()
            .bg(if on { p.accent.alpha(0.18) } else { p.text.alpha(0.06) });
        line = line.child(if on_panel {
            node.on_click(move |this: &mut Panel, _, cx| this.app.update(cx, |a, _| a.model_period = choice))
        } else {
            node
        });
    }
    line
}

fn axis_day(date: i64, today: &str) -> String {
    if clock::day_stamp_local(date) == today { "Today".into() } else { clock::day_month(date) }
}

fn daily_chart(app: &App, p: &Paint) -> Node {
    let days = &app.ledger.daily_spend;
    if days.is_empty() {
        return col();
    }
    let max = days.iter().fold(0.0_f64, |acc, day| acc.max(day.amount)).max(0.01);
    let today = clock::day_stamp_local(app.ledger.snapshot);
    let mut line = row().w_full().h(120).items_end().gap(2);
    for day in days {
        let height = ((day.amount / max) * 108.0).max(2.0);
        let color = if clock::day_stamp_local(day.date) == today { p.accent } else { p.accent.alpha(0.35) };
        line = line.child(col().grow().h(height as f32).rounded(2).bg(color));
    }
    let first = days.first().map(|day| axis_day(day.date, &today)).unwrap_or_default();
    let last = days.last().map(|day| axis_day(day.date, &today)).unwrap_or_default();
    card(p, col().w_full().gap(8)
        .child(row().w_full().justify_between()
            .child(section("Daily spend · this month", p))
            .child(text(format!("Budget {}", app.money_compact(app.daily_budget))).size(11).color(p.secondary)))
        .child(line)
        .child(row().w_full().justify_between()
            .child(text(first).size(11).color(p.secondary))
            .child(text(last).size(11).color(p.secondary))))
}

fn detail_kpi(app: &App, p: &Paint, today: bool) -> Node {
    let (title, usd, fraction, level, budget) = if today {
        ("Today", app.ledger.today_spend, app.today_fraction(), app.daily_level(), app.daily_budget)
    } else {
        ("This month", app.ledger.month_spend, app.month_fraction(), app.monthly_level(), app.monthly_budget)
    };
    card(p, col().w_full().gap(6)
        .child(section(title, p))
        .child(text(app.money(usd)).size(22).bold().mono().color(p.text).truncate())
        .child(bar(fraction, level_color(level, p), p.line, 6.0))
        .child(caption(format!("{} of {}", format::percent(fraction), app.money_compact(budget)), p)))
        .grow()
}

fn stat(title: &str, value: &str, note: Option<&str>, p: &Paint) -> Node {
    let mut column = col().grow().gap(2)
        .child(text(title).size(11).color(p.secondary))
        .child(text(value).size(13).bold().mono().color(p.text).truncate());
    if let Some(note) = note {
        column = column.child(text(note).size(11).color(p.secondary));
    }
    column
}

fn stats_card(app: &App, p: &Paint) -> Node {
    let count = app.ledger.today_request_count;
    let average = if count > 0 { app.ledger.today_spend / count as f64 } else { 0.0 };
    card(p, row().w_full()
        .child(stat("Requests", &format::count(count), Some("Today"), p))
        .child(stat("Tokens in", &format::tokens(app.ledger.today_tokens_in), None, p))
        .child(stat("Tokens out", &format::tokens(app.ledger.today_tokens_out), None, p))
        .child(stat("Avg / req", &format::money(app.display_amount(average), 3, &app.currency), None, p)))
}

fn member_models(app: &App, p: &Paint) -> Node {
    let rows: Vec<_> = app.ledger.today_models.iter().take(4).cloned().collect();
    if rows.is_empty() {
        return col();
    }
    let today = app.ledger.today_spend.max(0.01);
    let mut inner = col().w_full().gap(8).child(section("Today by model", p));
    for total in rows {
        inner = inner.child(col().w_full().gap(3)
            .child(row().w_full().items_center().gap(8)
                .child(dot(rgb(total.model.color())))
                .child(body(&total.model.id, p).truncate().w_full())
                .child(text(app.money(total.cost)).size(13).mono().color(p.text)))
            .child(bar(total.cost / today, rgb(total.model.color()), p.line, 3.0)));
    }
    card(p, inner)
}

fn driver_card(app: &App, p: &Paint) -> Node {
    let driver = &app.ledger.top_driver;
    let noun = if driver.requests == 1 { "request" } else { "requests" };
    card(p, col().w_full().gap(4)
        .child(section("Biggest cost driver today", p))
        .child(body(&driver.name, p).bold())
        .child(caption(format!("{} · {} {noun} · {}", app.money(driver.cost), format::count(driver.requests), driver.model.id), p))
        .child(text("View session ›").size(13).color(p.accent).on_click(|this: &mut Panel, _, cx| {
            this.app.update(cx, |a, _| {
                a.detail_tab = if a.is_member() { DetailTab::Models } else { DetailTab::Sessions };
                a.layout = Layout::Detailed;
            });
        })))
}

fn overview(app: &App, p: &Paint) -> Node {
    let mut column = col().w_full().gap(10);
    if app.should_alert() {
        column = column.child(banner(app, p));
    }
    column = column
        .child(subscriptions(app, p))
        .child(row().w_full().gap(8).child(detail_kpi(app, p, true)).child(detail_kpi(app, p, false)));
    if app.is_member() {
        column.child(member_models(app, p))
    } else {
        column.child(daily_chart(app, p)).child(stats_card(app, p)).child(driver_card(app, p))
    }
}

fn model_table(app: &App, p: &Paint, rows: &[model::ModelTotal], sort: u8, sortable: bool) -> Node {
    let mut shown = rows.to_vec();
    match sort {
        1 => shown.sort_by(|a, b| b.requests.cmp(&a.requests).then(a.model.id.cmp(&b.model.id))),
        2 => shown.sort_by(|a, b| a.model.id.cmp(&b.model.id)),
        _ => {}
    }
    let sum: f64 = shown.iter().map(|row| row.cost).sum();
    let sort_title = ["Cost", "Requests", "Name"][sort as usize];
    let sort_label = text(sort_title).size(11).color(if sortable { p.accent } else { p.secondary });
    let sort_label = if sortable {
        sort_label.on_click(|this: &mut Panel, _, _| this.model_sort = (this.model_sort + 1) % 3)
    } else {
        sort_label
    };
    let mut column = col().w_full().gap(8)
        .child(row().w_full().justify_between()
            .child(section("Spend by model", p))
            .child(sort_label))
        .child(caption(format!("{} total · {} models", app.money(sum), format::count(shown.len() as i64)), p))
        .child(row().w_full()
            .child(caption("Model", p).w_full())
            .child(caption("Req", p).w(48))
            .child(caption("$/1K req", p).w(72))
            .child(caption("Cost", p).w(72)));
    for total in shown {
        let over = app.model_caps.get(&total.model.id).copied().filter(|cap| total.cost > *cap);
        let mut line = col().w_full().gap(2).child(row().w_full().items_center()
            .child(row().w_full().items_center().gap(6).child(dot(rgb(total.model.color()))).child(body(&total.model.id, p).truncate()))
            .child(text(format::count(total.requests)).size(12).mono().color(p.text).w(48))
            .child(text(app.money_compact(total.per_thousand())).size(12).mono().color(p.text).w(72))
            .child(text(app.money(total.cost)).size(12).mono().color(p.text).w(72)));
        if let Some(cap) = over {
            line = line.child(caption(format!("Over {} cap", app.money_compact(cap)), p).color(p.red));
        }
        column = column.child(line);
    }
    column
}

fn models_tab(app: &App, p: &Paint, sort: u8) -> Node {
    let rows = app.model_totals(app.model_period);
    col().w_full().gap(10)
        .child(chips(p, app.model_period, app.is_member(), true))
        .child(model_table(app, p, &rows, sort, true))
}

fn sessions_tab(app: &App, p: &Paint, period: DateRange) -> Node {
    let owned = app.requests_in(period);
    let refs: Vec<&UsageRequest> = owned.iter().collect();
    let totals = model::conversation_totals(&refs);
    let mut column = col().w_full().gap(8)
        .child(session_chips(period, p))
        .child(section("Sessions", p));
    if totals.is_empty() {
        column = column.child(caption("No sessions in this range.", p));
    }
    for total in totals {
        column = column.child(row().w_full().items_center().justify_between()
            .child(col().w_full().child(body(&total.name, p).truncate()).child(caption(format!("{} · {} requests", total.model_label, format::count(total.requests)), p)))
            .child(text(app.money(total.cost)).size(13).mono().color(p.text)));
    }
    column
}

fn session_chips(selected: DateRange, p: &Paint) -> Node {
    let mut line = row().gap(6);
    for choice in DateRange::chips() {
        let on = choice == selected;
        line = line.child(
            text(choice.chip()).size(11).color(if on { p.text } else { p.secondary }).px(8).py(4).rounded_full()
                .bg(if on { p.accent.alpha(0.18) } else { p.text.alpha(0.06) })
                .on_click(move |this: &mut Panel, _, _| this.session_period = choice),
        );
    }
    line
}

fn requests_tab(app: &App, p: &Paint) -> Node {
    let mut column = col().w_full().gap(6).child(section("Recent requests", p));
    if app.ledger.requests.is_empty() {
        column = column.child(caption("No requests in this window.", p));
    }
    for request in app.ledger.requests.iter().take(12) {
        let status = if request.is_error() { "not billed" } else { "ok" };
        column = column.child(row().w_full().items_center().gap(8)
            .child(col().w_full()
                .child(body(&request.model.id, p).truncate())
                .child(caption(format!("{} · {} · {}", clock::request_time(request.time), request.conversation, status), p)))
            .child(text(app.money(request.cost)).size(12).mono().color(if request.is_error() { p.secondary } else { p.text })));
    }
    column.child(text("Open Usage History ›").size(13).color(p.accent).on_click(|this: &mut Panel, _, cx| {
        this.app.update(cx, |a, cx| open_history(a, cx));
    }))
}

fn detailed(app: &App, p: &Paint, sort: u8, session: DateRange) -> Node {
    let page = match app.detail_tab {
        DetailTab::Overview => overview(app, p),
        DetailTab::Models => models_tab(app, p, sort),
        DetailTab::Sessions => sessions_tab(app, p, session),
        DetailTab::Requests => requests_tab(app, p),
    };
    let mut foot = row().w_full().px(16).py(10).items_center().border_t(1, p.line);
    if !app.is_member() {
        foot = foot.child(native::button("Open Usage History…").on_change(|this: &mut Panel, _, cx| {
            this.app.update(cx, |a, cx| open_history(a, cx));
        }));
    }
    foot = foot.child(spacer()).child(native::button("Quit").on_change(|_: &mut Panel, _, cx| cx.quit()));
    col().w(360).h(580)
        .child(col().px(16).pt(14).pb(10).gap(8)
            .child(title_row(p, header_tools(app, p, true, false)))
            .child(popover_notice(app, p)))
        .child(tabs(app, p).px(12))
        .child(col().scroll_y().grow().p(12).child(page))
        .child(foot)
}

fn loading(p: &Paint) -> Node {
    col().w(320).h(280).p(16).gap(12).items_center()
        .child(title_row(p, col()).w_full())
        .child(spacer())
        .child(native::spinner())
        .child(text("Loading usage…").size(15).bold().color(p.text))
        .child(spacer())
}

fn empty(app: &App, p: &Paint) -> Node {
    col().w(320).p(16).gap(12).items_center()
        .child(title_row(p, col()).w_full())
        .child(symbol("chart.bar.fill").w(28).h(28).color(p.secondary))
        .child(text("No requests yet today").size(15).bold().color(p.text))
        .child(caption(format!("This month: {}.", app.money(app.ledger.month_spend)), p))
        .child(native::button("Refresh").on_change(|this: &mut Panel, _, cx| this.app.update(cx, |a, cx| a.refresh(cx))))
}

fn failed(app: &App, p: &Paint) -> Node {
    let message = app.load_error.clone().unwrap_or_else(|| "Couldn’t reach the gateway.".into());
    let action = app.load_failure.as_ref().map(|f| f.action.clone()).unwrap_or_default();
    let mut column = col().w(320).p(16).gap(12).items_center()
        .child(title_row(p, col()).w_full())
        .child(text(message).size(13).color(p.text).w_full().lines(4))
        .child(caption(action, p));
    if unapproved(app) {
        column = column.child(native::default_button("Allow this host").w_full().on_change(|this: &mut Panel, _, cx| {
            this.app.update(cx, |a, cx| a.allow_host(cx));
        }));
    } else {
        column = column.child(native::default_button("Retry").w_full().on_change(|this: &mut Panel, _, cx| {
            this.app.update(cx, |a, cx| a.reload_spend(cx));
        }));
    }
    column
        .child(native::button("Copy report").w_full().on_change(|this: &mut Panel, _, cx| this.app.update(cx, |a, _| a.copy_report())))
        .child(native::button("Sign out").w_full().on_change(|this: &mut Panel, _, cx| this.app.update(cx, |a, cx| a.sign_out(cx))))
}

struct Panel {
    app: Entity<App>,
    id: StatusItemId,
    model_sort: u8,
    session_period: DateRange,
}

impl Holds for Panel {
    fn app(&self) -> Entity<App> { self.app }
}

impl View for Panel {
    fn render(&mut self, cx: &mut Cx) -> Node {
        let sort = self.model_sort;
        let session = self.session_period;
        let app = self.app.read(cx);
        let p = panel_paint();
        let body = if app.show_connect && !app.signed_in {
            sign_in_form::<Panel>(app, &p, true, 320.0)
        } else if app.gateway_enabled() {
            match app.phase() {
                Screen::Loading => loading(&p),
                Screen::Failed => failed(app, &p),
                Screen::Empty => empty(app, &p),
                Screen::Live => match app.layout {
                    Layout::Detailed => detailed(app, &p, sort, session),
                    Layout::Alert => alert(app, &p),
                    Layout::Compact => compact(app, &p, false),
                },
                Screen::SignedOut => compact(app, &p, true),
            }
        } else {
            compact(app, &p, false)
        };
        body.self_start().bg(p.window).on_key("escape", |this: &mut Panel, _, cx| cx.close_status_item_popover(this.id))
    }
}

fn labeled_popup<V: 'static>(label: &str, items: &[&str], selected: usize, key: &str, p: &Paint, change: impl Fn(&mut V, &Event, &mut Cx) + 'static) -> Node {
    col().w_full().gap(4)
        .child(caption(label, p))
        .child(native::popup(items, selected).key(key).on_change(change))
}

fn general_page(app: &App, p: &Paint, login: LoginItem, login_error: Option<&str>) -> Node {
    let styles: Vec<&str> = MenuStyle::all().iter().map(|s| s.title()).collect();
    let style_index = MenuStyle::all().iter().position(|s| *s == app.menu_style).unwrap_or(0);
    let refresh_index = REFRESH_SECS.iter().position(|s| *s == app.refresh_seconds).unwrap_or(2);
    let currency_labels: Vec<String> = CURRENCIES.iter().map(|c| format!("{} · {}", c.code, c.name)).collect();
    let currency_refs: Vec<&str> = currency_labels.iter().map(String::as_str).collect();
    let currency_index = CURRENCIES.iter().position(|c| c.code == app.currency).unwrap_or(0);
    let days: Vec<&str> = DayStart::all().iter().map(|d| d.title()).collect();
    let day_index = DayStart::all().iter().position(|d| *d == app.day_start).unwrap_or(0);
    let looks: Vec<&str> = Appearance::all().iter().map(|a| a.title()).collect();
    let look_index = Appearance::all().iter().position(|a| *a == app.appearance).unwrap_or(0);
    let login_on = matches!(login, LoginItem::On | LoginItem::NeedsApproval);
    let mut page = col().w_full().gap(14)
        .child(row().w_full().items_center().justify_between()
            .child(body("Launch at login", p))
            .child(native::switch(login_on).key("login").on_change(|this: &mut Settings, e, cx| {
                let on = e.value >= 0.5;
                match cx.set_login_item(on) {
                    Ok(_) => this.login_error = None,
                    Err(err) => this.login_error = Some(err),
                }
            })))
        .child(caption(match login {
            LoginItem::NeedsApproval => "Allow Tally in System Settings > General > Login Items.",
            LoginItem::Unavailable => "Opening at login needs the built app.",
            _ => "",
        }, p))
        .child(labeled_popup::<Settings>("Menu bar shows", &styles, style_index, "menu-style", p, |this, e, cx| {
            let index = e.value as usize;
            this.app.update(cx, |a, _| {
                if let Some(style) = MenuStyle::all().get(index).copied() {
                    a.menu_style = style;
                    a.persist();
                }
            });
        }))
        .child(section("Shown on the menu bar", p));
    for source in SOURCES {
        let on = app.source_on(source);
        page = page.child(row().w_full().items_center().justify_between()
            .child(body(source_title(source), p))
            .child(native::switch(on).key(format!("source-{source}")).on_change(move |this: &mut Settings, e, cx| {
                this.app.update(cx, |a, cx| a.set_source(source, e.value >= 0.5, cx));
            })));
    }
    page = page
        .child(caption("Turn on only the plans you use. Gateway is spend from your gateway. Codex, Claude, Grok, and Cursor use the sign-in already on this Mac.", p))
        .child(labeled_popup::<Settings>("Refresh interval", &REFRESH_LABELS, refresh_index, "refresh", p, |this, e, cx| {
            let seconds = REFRESH_SECS.get(e.value as usize).copied().unwrap_or(60);
            this.app.update(cx, |a, _| {
                a.refresh_seconds = seconds;
                a.persist();
            });
        }))
        .child(caption("Reloads gateway spend and the plans on this Mac.", p))
        .child(labeled_popup::<Settings>("Currency", &currency_refs, currency_index, "currency", p, |this, e, cx| {
            let code = CURRENCIES.get(e.value as usize).map(|c| c.code).unwrap_or("USD");
            this.app.update(cx, |a, _| a.set_currency(code));
        }));
    if app.currency != "USD" {
        let rate = if app.units_per_usd.fract() == 0.0 { format!("{}", app.units_per_usd as i64) } else { format!("{}", app.units_per_usd) };
        page = page
            .child(caption("1 USD equals", p))
            .child(native::field(&rate).key("rate").on_change(|this: &mut Settings, e, cx| {
                let text = e.text.to_string();
                this.app.update(cx, |a, _| {
                    if let Ok(n) = text.trim().parse::<f64>() {
                        if n > 0.0 { a.units_per_usd = n; }
                    }
                    a.persist();
                });
            }))
            .child(caption("Gateway prices are in USD. The rate only changes what you see.", p));
    }
    page = page
        .child(labeled_popup::<Settings>("Day starts at", &days, day_index, "day-start", p, |this, e, cx| {
            let index = e.value as usize;
            this.app.update(cx, |a, _| {
                if let Some(day) = DayStart::all().get(index).copied() { a.set_day_start(day); }
            });
        }))
        .child(labeled_popup::<Settings>("Appearance", &looks, look_index, "appearance", p, |this, e, cx| {
            let index = e.value as usize;
            this.app.update(cx, |a, _| {
                if let Some(look) = Appearance::all().get(index).copied() {
                    a.appearance = look;
                    a.persist();
                }
            });
        }))
        .child(caption("Budgets reset at the selected time. Use UTC to match the gateway’s billing day.", p));
    if let Some(err) = login_error {
        page = page.child(caption(err, p).color(p.red));
    }
    page
}

fn profile_summary(app: &App, p: &Paint) -> Node {
    let org = if app.organization.is_empty() { "Organization not set".into() } else { app.organization.clone() };
    let access = if app.permissions.is_empty() { "Read spend logs".into() } else { app.permissions.join(", ") };
    col().w_full().gap(2)
        .child(caption(format!("Source: {}", app.profile_source), p))
        .child(caption(format!("Profile host: {}", if app.profile_host.is_empty() { "This Mac" } else { &app.profile_host }), p))
        .child(caption(org, p))
        .child(caption(format!("Spend host: {}", app.spend_host_label()), p))
        .child(caption(format!("Key page: {}", gateway::report_host(&app.key_page)), p))
        .child(caption(format!("Access: {access}. Scope: {}.", app.scope_title()), p))
        .child(caption("The key is sent only to the spend host.", p))
}

fn gateway_page(app: &App, p: &Paint, confirm: bool, link_notice: Option<&str>) -> Node {
    let versions: Vec<String> = GatewayVersion::all().iter().map(|v| v.title()).collect();
    let version_refs: Vec<&str> = versions.iter().map(String::as_str).collect();
    let version_index = GatewayVersion::all().iter().position(|v| *v == app.version).unwrap_or(0);
    let scope_index = SCOPES.iter().position(|s| *s == app.profile_scope).unwrap_or(0);
    let mut page = col().w_full().gap(12);
    if app.signed_in {
        page = page.child(card(p, row().w_full().gap(12).items_center()
            .child(symbol("checkmark.circle.fill").w(22).h(22).color(p.green))
            .child(col().w_full().gap(2)
                .child(text("Connected").size(15).bold().color(p.text))
                .child(caption("API key stored in Keychain", p))
                .child(if let Some(notice) = &app.load_notice { if app.load_error.is_none() { caption(notice, p) } else { col() } } else { col() }))
            .child(native::button("Sign Out").on_change(|this: &mut Settings, _, _| this.confirm_sign_out = true))));
        if confirm {
            page = page.child(caption("This removes the saved key from Keychain. If an operator issued it, Tally asks the operator to revoke it.", p))
                .child(row().gap(8)
                    .child(native::default_button("Sign out").on_change(|this: &mut Settings, _, cx| {
                        this.confirm_sign_out = false;
                        this.app.update(cx, |a, cx| a.sign_out(cx));
                    }))
                    .child(native::button("Cancel").on_change(|this: &mut Settings, _, _| this.confirm_sign_out = false)));
        }
    } else {
        page = page.child(caption("Not connected. Open Tally from the menu bar to sign in.", p));
    }
    page = page.child(section("Create connection profile", p)).child(profile_summary(app, p))
        .child(caption("Organization", p))
        .child(field_commit::<Settings>("org", &app.organization, "org"))
        .child(labeled_popup::<Settings>("Scope", &SCOPE_TITLES, scope_index, "scope", p, |this, e, cx| {
            let scope = SCOPES.get(e.value as usize).copied().unwrap_or("this key");
            this.app.update(cx, |a, _| {
                a.profile_scope = scope.into();
                a.note_gateway_edit();
            });
        }))
        .child(caption("Gateway URL", p))
        .child(field_commit::<Settings>("gateway", &app.gateway_url, "gateway"))
        .child(labeled_popup::<Settings>("Adapter", &version_refs, version_index, "adapter", p, |this, e, cx| {
            let index = e.value as usize;
            this.app.update(cx, |a, cx| {
                if let Some(version) = GatewayVersion::all().get(index).copied() {
                    a.version = version;
                    a.note_gateway_edit();
                    reload_if_ready(a, cx);
                }
            });
        }))
        .child(caption("Spend URL", p))
        .child(field_commit::<Settings>("spend", &app.spend_url(), "spend"))
        .child(caption("Key page URL", p))
        .child(field_commit::<Settings>("key-page", &app.key_page, "key"))
        .child(caption("Help URL", p))
        .child(field_commit::<Settings>("help", &app.help_url, "help"))
        .child(caption("Authorization URL", p))
        .child(field_commit::<Settings>("authorization", &app.authorization_url, "auth"))
        .child(caption("Token URL", p))
        .child(field_commit::<Settings>("token", &app.token_url, "token"))
        .child(caption("Revocation URL", p))
        .child(field_commit::<Settings>("revocation", &app.revocation_url, "revoke"))
        .child(caption("Client ID", p))
        .child(field_commit::<Settings>("client", &app.client_id, "client"))
        .child(row().gap(8)
            .child(native::button("Import…").on_change(|this: &mut Settings, _, cx| import_profile(this, cx)))
            .child(native::button("Export…").on_change(|this: &mut Settings, _, cx| export_profile(this, cx))))
        .child(caption("Hosted profile URL", p))
        .child(field_commit::<Settings>("hosted", &app.hosted_profile_url, "hosted"))
        .child(native::button("Copy setup link").on_change(|this: &mut Settings, _, cx| {
            this.app.update(cx, |a, _| {
                match gateway::setup_link(a.hosted_profile_url.trim()) {
                    Ok(link) => {
                        pasteboard::general().set(&[pasteboard::Item::Text(&link)]);
                        a.key_error = None;
                    }
                    Err(failure) => a.key_error = Some(failure.message),
                }
            });
            if this.app.read(cx).key_error.is_none() {
                this.link_notice = Some("Copied the setup link.".into());
            } else {
                this.link_notice = None;
            }
        }));
    if let Some(notice) = link_notice {
        page = page.child(body(notice, p));
    }
    page = page.child(native::button("Open key page").on_change(|this: &mut Settings, _, cx| {
        this.app.update(cx, |a, cx| a.key_error = a.open_key_page(cx));
    }));
    if app.shows_exchange() {
        page = page.child(native::button("Sign in").on_change(|this: &mut Settings, _, cx| {
            this.app.update(cx, |a, cx| a.auth_error = a.begin_tracking(cx));
        }));
    }
    page = page.child(notice(&app.auth_error, p));
    if app.signed_in && !app.key_approved() {
        page = page.child(native::default_button("Send the saved key to this host").on_change(|this: &mut Settings, _, cx| {
            this.app.update(cx, |a, cx| a.allow_host(cx));
        }));
    }
    if app.replacing_key {
        page = page.child(row().w_full().gap(8)
            .child(native::secure_field(&app.draft_key).key("replace-key").w_full().on_change(|this: &mut Settings, e, cx| {
                let text = e.text.to_string();
                this.app.update(cx, |a, _| a.draft_key = text);
            }))
            .child(native::default_button(if app.loading { "Checking…" } else { "Save" }).enabled(!app.loading).on_change(|this: &mut Settings, _, cx| {
                this.app.update(cx, |a, cx| {
                    let key = a.draft_key.clone();
                    a.key_error = a.replace_key(&key, cx);
                });
            })));
    } else {
        page = page.child(row().w_full().items_center().justify_between()
            .child(text(if app.signed_in { app.masked_key() } else { "Not set".into() }).size(13).mono().color(p.secondary))
            .child(native::button("Change…").on_change(|this: &mut Settings, _, cx| {
                this.app.update(cx, |a, _| {
                    a.replacing_key = true;
                    a.draft_key.clear();
                    a.key_error = None;
                });
            })));
    }
    page = page.child(notice(&app.key_error, p)).child(notice(&app.profile_error, p))
        .child(caption("Export the profile, host that file at an https address, paste the address, and copy the setup link. The link does not include a key. API keys are stored in the macOS Keychain. Prompts and outputs are never stored. Replacing or deleting the key here does not revoke it at the gateway.", p));
    page
}

fn import_profile(_this: &mut Settings, cx: &mut Cx) {
    let me = cx.entity::<Settings>();
    cx.open_panel(OpenPanel::files().types(&["json"]), &me, |this, e, cx| {
        let Some(path) = e.paths.first().cloned() else { return };
        match std::fs::read(&path) {
            Ok(bytes) => this.app.update(cx, |a, cx| a.profile_error = a.import_profile_bytes(&bytes, "Imported file", "This Mac", cx)),
            Err(_) => this.app.update(cx, |a, _| a.profile_error = Some("Couldn’t read that file.".into())),
        }
    });
}

fn export_profile(_this: &mut Settings, cx: &mut Cx) {
    let me = cx.entity::<Settings>();
    cx.save_panel(SavePanel::new().name("tally-profile.json").types(&["json"]).prompt("Export"), &me, |this, e, cx| {
        let Some(path) = e.paths.first().cloned() else { return };
        this.app.update(cx, |a, _| {
            a.profile_error = match a.export_profile() {
                Ok(text) => std::fs::write(&path, text).err().map(|_| "Couldn’t write that file.".into()),
                Err(err) => Some(err),
            };
        });
    });
}

fn budgets_page(app: &App, p: &Paint, cap_model: &str) -> Node {
    let models = app.known_models();
    let names: Vec<String> = models.iter().map(|m| m.id.clone()).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let selected = names.iter().position(|id| id == cap_model).unwrap_or(0);
    let current = names.get(selected).cloned().unwrap_or_default();
    let cap_shown = app.model_caps.get(&current).map(|n| shown_number(app, *n)).unwrap_or_default();
    let mut caps = col().w_full().gap(4);
    for (model, cap) in &app.model_caps {
        caps = caps.child(caption(format!("{model}: {}", app.money(*cap)), p));
    }
    let mut page = col().w_full().gap(12)
        .child(caption("Daily budget", p))
        .child(native::field(&shown_number(app, app.daily_budget)).key("daily").on_change(|this: &mut Settings, e, cx| {
            let text = e.text.to_string();
            this.app.update(cx, |a, _| {
                if let Some(usd) = usd_from_shown(a, &text) { a.daily_budget = usd; }
                a.persist();
            });
        }))
        .child(caption("Monthly budget", p))
        .child(native::field(&shown_number(app, app.monthly_budget)).key("monthly").on_change(|this: &mut Settings, e, cx| {
            let text = e.text.to_string();
            this.app.update(cx, |a, _| {
                if let Some(usd) = usd_from_shown(a, &text) { a.monthly_budget = usd; }
                a.persist();
            });
        }))
        .child(row().w_full().items_center().justify_between()
            .child(body(format!("Warning at {}%", (app.warning_threshold * 100.0).round() as i64), p))
            .child(native::stepped_slider(app.warning_threshold as f32, 0.5..=0.95, 0.05).w(180).key("threshold").on_change(|this: &mut Settings, e, cx| {
                if e.phase != Phase::Ended { return; }
                this.app.update(cx, |a, _| {
                    a.warning_threshold = (e.value as f64).clamp(0.5, 0.95);
                    a.persist();
                });
            })))
        .child(row().w_full().items_center().justify_between()
            .child(body("Notify when exceeded", p))
            .child(native::switch(app.notify_over).key("notify-over").on_change(|this: &mut Settings, e, cx| {
                this.app.update(cx, |a, _| { a.notify_over = e.value >= 0.5; a.persist(); });
            })))
        .child(row().w_full().items_center().justify_between()
            .child(body("Notify at warning", p))
            .child(native::switch(app.notify_warning).key("notify-warning").on_change(|this: &mut Settings, e, cx| {
                this.app.update(cx, |a, _| { a.notify_warning = e.value >= 0.5; a.persist(); });
            })))
        .child(section("Per-model limits", p));
    if names.is_empty() {
        page = page.child(caption("Caps appear after a model is seen.", p));
    } else {
        page = page
            .child(native::popup(&refs, selected).key("cap-model").on_change(move |this: &mut Settings, e, cx| {
                let index = e.value as usize;
                let name = this.app.read(cx).known_models().get(index).map(|m| m.id.clone()).unwrap_or_default();
                this.cap_model = name;
            }))
            .child(native::field(if app.cap_draft.is_empty() { &cap_shown } else { &app.cap_draft }).key("cap").on_change(move |this: &mut Settings, e, cx| {
                let text = e.text.trim().to_string();
                let model = this.cap_model.clone();
                this.app.update(cx, |a, _| {
                    let model = if model.is_empty() { a.known_models().first().map(|m| m.id.clone()).unwrap_or_default() } else { model };
                    if model.is_empty() { return; }
                    if text.is_empty() {
                        a.model_caps.remove(&model);
                    } else if let Ok(shown) = text.parse::<f64>() {
                        if let Some(usd) = usd_from_shown(a, &text) {
                            if usd > 0.0 { a.model_caps.insert(model, usd); }
                        }
                        let _ = shown;
                    }
                    a.cap_draft = text;
                    a.persist();
                });
            }))
            .child(caps);
    }
    page.child(caption("Budgets are monitored only — Tally does not block requests. Enforce hard limits in the gateway.", p))
}

struct Settings {
    app: Entity<App>,
    confirm_sign_out: bool,
    link_notice: Option<String>,
    login_error: Option<String>,
    cap_model: String,
}

impl Holds for Settings {
    fn app(&self) -> Entity<App> { self.app }
}

impl View for Settings {
    fn render(&mut self, cx: &mut Cx) -> Node {
        let system_dark = cx.is_dark();
        let login = cx.login_item();
        let confirm = self.confirm_sign_out;
        let notice = self.link_notice.clone();
        let login_error = self.login_error.clone();
        let cap_model = self.cap_model.clone();
        let app = self.app.read(cx);
        let p = paint(app.appearance.dark(system_dark));
        let page = match app.settings_tab {
            1 => gateway_page(app, &p, confirm, notice.as_deref()),
            2 => budgets_page(app, &p, &cap_model),
            _ => general_page(app, &p, login, login_error.as_deref()),
        };
        col().size_full().bg(p.window).p(16).gap(12)
            .child(native::segmented(&["General", "Gateway", "Budgets"], app.settings_tab.min(2)).key("settings-tab").on_change(|this: &mut Settings, e, cx| {
                let tab = e.value as usize;
                this.app.update(cx, |a, _| a.settings_tab = tab);
            }))
            .child(col().scroll_y().grow().child(page))
    }
}

fn csv_cell(value: &str) -> String {
    if value.contains([',', '"', '\n']) { format!("\"{}\"", value.replace('"', "\"\"")) } else { value.into() }
}

fn csv_of(app: &App) -> String {
    let mut out = String::from("time,model,session,input,output,cost_usd,status,request_id\n");
    for row in app.filtered_requests() {
        out.push_str(&format!(
            "{},{},{},{},{},{:.6},{},{}\n",
            csv_cell(&clock::stamp_utc(row.time)),
            csv_cell(&row.model.id),
            csv_cell(&row.conversation),
            row.input,
            row.output,
            row.cost,
            row.status,
            csv_cell(&row.request_id),
        ));
    }
    out
}

fn history_sidebar(app: &App, p: &Paint) -> Node {
    let mut views = col().w_full().gap(2).child(section("Views", p));
    for view in HistoryView::all() {
        let on = view == app.history_view;
        views = views.child(
            text(view.title()).size(13).color(if on { p.text } else { p.secondary }).w_full().p(6).rounded(6)
                .bg(if on { p.accent.alpha(0.18) } else { Color::TRANSPARENT })
                .on_click(move |this: &mut History, _, cx| this.app.update(cx, |a, _| {
                    a.history_view = view;
                    if view == HistoryView::Errors { a.history_status = StatusFilter::Errors; }
                })),
        );
    }
    let ranges: Vec<&str> = DateRange::all().iter().map(|r| r.title()).collect();
    let range_index = DateRange::all().iter().position(|r| *r == app.history_range).unwrap_or(1);
    let mut models = vec!["All models".to_string()];
    models.extend(app.known_models().into_iter().map(|m| m.id));
    let model_refs: Vec<&str> = models.iter().map(String::as_str).collect();
    let model_index = models.iter().position(|m| m == &app.history_model).unwrap_or(0);
    let mut sessions = vec!["All".to_string()];
    sessions.extend(app.known_conversations());
    let session_refs: Vec<&str> = sessions.iter().map(String::as_str).collect();
    let session_index = sessions.iter().position(|s| s == &app.history_conversation).unwrap_or(0);
    let statuses: Vec<&str> = StatusFilter::all().iter().map(|s| s.title()).collect();
    let status_index = StatusFilter::all().iter().position(|s| *s == app.history_status).unwrap_or(0);
    let model_owned = models.clone();
    let session_owned = sessions.clone();
    col().w(220).h_full().p(12).gap(12).bg(p.card)
        .child(views)
        .child(section("Filters", p))
        .child(labeled_popup::<History>("Date range", &ranges, range_index, "history-range", p, |this, e, cx| {
            let index = e.value as usize;
            this.app.update(cx, |a, _| {
                if let Some(range) = DateRange::all().get(index).copied() { a.history_range = range; }
            });
        }))
        .child(labeled_popup::<History>("Model", &model_refs, model_index, "history-model", p, move |this, e, cx| {
            let name = model_owned.get(e.value as usize).cloned().unwrap_or_else(|| "All models".into());
            this.app.update(cx, |a, _| a.history_model = name);
        }))
        .child(labeled_popup::<History>("Session", &session_refs, session_index, "history-session", p, move |this, e, cx| {
            let name = session_owned.get(e.value as usize).cloned().unwrap_or_else(|| "All".into());
            this.app.update(cx, |a, _| a.history_conversation = name);
        }))
        .child(labeled_popup::<History>("Status", &statuses, status_index, "history-status", p, |this, e, cx| {
            let index = e.value as usize;
            this.app.update(cx, |a, _| {
                if let Some(status) = StatusFilter::all().get(index).copied() { a.history_status = status; }
            });
        }))
}

fn history_kpi(title: &str, value: &str, p: &Paint) -> Node {
    col().grow().p(12).gap(4).bg(p.card).rounded(10)
        .child(text(title).size(11).color(p.secondary))
        .child(text(value).size(20).bold().mono().color(p.text).truncate())
}

fn history_kpis(app: &App, rows: &[UsageRequest], p: &Paint) -> Node {
    let spend: f64 = rows.iter().map(|row| row.cost).sum();
    let input: i64 = rows.iter().map(|row| row.input).sum();
    let output: i64 = rows.iter().map(|row| row.output).sum();
    let errors = rows.iter().filter(|row| row.is_error()).count();
    let rate = if rows.is_empty() { 0.0 } else { errors as f64 / rows.len() as f64 * 100.0 };
    row().w_full().gap(8)
        .child(history_kpi("Spend", &app.money(spend), p))
        .child(history_kpi("Requests", &format::count(rows.len() as i64), p))
        .child(history_kpi("Input tokens", &format::tokens(input), p))
        .child(history_kpi("Output tokens", &format::tokens(output), p))
        .child(history_kpi("Errors", &format!("{} ({rate:.1}%)", format::count(errors as i64)), p))
}

fn history_detail(app: &App, p: &Paint, limit: usize, export_error: Option<&str>) -> Node {
    let owned = app.filtered_requests();
    let shown = owned.len().min(limit);
    let mut page = col().w_full().gap(8);
    match app.history_view {
        HistoryView::Models => {
            let refs: Vec<&UsageRequest> = owned.iter().collect();
            page = page.child(model_table(app, p, &model::model_totals(&refs), 0, false));
        }
        HistoryView::Sessions => {
            let refs: Vec<&UsageRequest> = owned.iter().collect();
            for total in model::conversation_totals(&refs) {
                page = page.child(row().w_full().justify_between()
                    .child(col().w_full().child(body(&total.name, p)).child(caption(format!("{} · {} requests", total.model_label, format::count(total.requests)), p)))
                    .child(text(app.money(total.cost)).size(13).mono().color(p.text)));
            }
        }
        HistoryView::Requests | HistoryView::Errors => {
            for request in owned.iter().take(shown) {
                let mark = if request.is_error() { "error" } else { "ok" };
                page = page.child(row().w_full().gap(8).items_center()
                    .child(col().w_full()
                        .child(body(&request.model.id, p).truncate())
                        .child(caption(format!("{} · {} · {} in / {} out · {mark}", clock::request_time(request.time), request.conversation, format::tokens(request.input), format::tokens(request.output)), p)))
                    .child(text(app.money(request.cost)).size(12).mono().color(p.text)));
            }
        }
    }
    if owned.len() > shown {
        page = page.child(native::button("Load more").on_change(|this: &mut History, _, _| this.limit += 50));
    }
    col().grow().h_full().p(16).gap(12)
        .child(row().w_full().items_center().justify_between()
            .child(text("Usage History").size(15).bold().color(p.text))
            .child(native::button("Export CSV…").on_change(|_: &mut History, _, cx| {
                let me = cx.entity::<History>();
                cx.save_panel(SavePanel::new().name("tally-usage.csv").types(&["csv"]).prompt("Export"), &me, |this, e, cx| {
                    let Some(path) = e.paths.first().cloned() else { return };
                    let csv = csv_of(this.app.read(cx));
                    this.export_error = std::fs::write(&path, csv).err().map(|_| "Check that you can write to that folder and try again.".into());
                });
            })))
        .child(native::search_field(&app.history_query).key("history-search").on_change(|this: &mut History, e, cx| {
            let text = e.text.to_string();
            this.app.update(cx, |a, _| a.history_query = text);
        }))
        .child(history_kpis(app, &owned, p))
        .child(if let Some(err) = export_error { caption(err, p).color(p.red) } else { col() })
        .child(caption(format!("Showing 1–{shown} of {}", format::count(owned.len() as i64)), p))
        .child(col().scroll_y().grow().bg(p.card).rounded(8).p(12).child(page))
}

struct History {
    app: Entity<App>,
    limit: usize,
    seen_view: HistoryView,
    seen_range: DateRange,
    export_error: Option<String>,
}

impl View for History {
    fn render(&mut self, cx: &mut Cx) -> Node {
        let system_dark = cx.is_dark();
        let (view, range) = {
            let app = self.app.read(cx);
            (app.history_view, app.history_range)
        };
        if view != self.seen_view || range != self.seen_range {
            self.limit = 50;
            self.seen_view = view;
            self.seen_range = range;
        }
        let limit = self.limit;
        let export_error = self.export_error.clone();
        let app = self.app.read(cx);
        let p = paint(app.appearance.dark(system_dark));
        row().size_full().bg(p.window)
            .child(history_sidebar(app, &p))
            .child(history_detail(app, &p, limit, export_error.as_deref()))
    }
}

struct ConnectWin {
    app: Entity<App>,
}

impl Holds for ConnectWin {
    fn app(&self) -> Entity<App> { self.app }
}

impl View for ConnectWin {
    fn render(&mut self, cx: &mut Cx) -> Node {
        let system_dark = cx.is_dark();
        let app = self.app.read(cx);
        let p = paint(app.appearance.dark(system_dark));
        let body = if app.signed_in {
            let mut column = col().w_full().gap(12)
                .child(text("Connect to gateway").size(15).bold().color(p.text))
                .child(profile_summary(app, &p));
            if app.loading_setup {
                column = column.child(caption("Downloading the profile…", &p));
            }
            column = column.child(notice(&app.setup_error, &p));
            if !app.key_approved() {
                column = column.child(native::default_button("Send the saved key to this host").on_change(|this: &mut ConnectWin, _, cx| {
                    this.app.update(cx, |a, cx| a.allow_host(cx));
                }));
            } else if app.setup_error.is_none() && !app.loading_setup {
                column = column.child(caption("This Mac already has a key for this spend host.", &p));
            }
            column.child(native::button("Copy report").on_change(|this: &mut ConnectWin, _, cx| {
                this.app.update(cx, |a, _| a.copy_report());
            }))
        } else {
            sign_in_form::<ConnectWin>(app, &p, false, 328.0)
        };
        col().size_full().scroll_y().bg(p.window).p(16).child(body)
    }
}

fn open_window(app: &mut App, cx: &mut Cx, slot: WindowSlot, title: &str, w: f32, h: f32) {
    let existing = match slot {
        WindowSlot::Settings => app.settings_window,
        WindowSlot::History => app.history_window,
        WindowSlot::Connect => app.connect_window,
    };
    if let Some(id) = existing {
        cx.activate_window(id);
        return;
    }
    let me = app.me.expect("app entity");
    let (id, root) = match slot {
        WindowSlot::Settings => {
            let view = cx.new(Settings { app: me, confirm_sign_out: false, link_notice: None, login_error: None, cap_model: String::new() });
            (cx.window(Window::new(title).size(w, h).activate(true), view), me)
        }
        WindowSlot::History => {
            let view = cx.new(History { app: me, limit: 50, seen_view: app.history_view, seen_range: app.history_range, export_error: None });
            (cx.window(Window::new(title).size(w, h).min_size(960, 560).activate(true), view), me)
        }
        WindowSlot::Connect => {
            let view = cx.new(ConnectWin { app: me });
            (cx.window(Window::new(title).size(w, h).activate(true), view), me)
        }
    };
    match slot {
        WindowSlot::Settings => app.settings_window = Some(id),
        WindowSlot::History => app.history_window = Some(id),
        WindowSlot::Connect => app.connect_window = Some(id),
    }
    cx.on_window_closed(id, &root, move |a, _| match slot {
        WindowSlot::Settings => a.settings_window = None,
        WindowSlot::History => a.history_window = None,
        WindowSlot::Connect => a.connect_window = None,
    });
}

#[derive(Clone, Copy)]
enum WindowSlot {
    Settings,
    History,
    Connect,
}

fn open_settings(app: &mut App, cx: &mut Cx) {
    open_window(app, cx, WindowSlot::Settings, "Settings", 560.0, 500.0);
}

fn open_history(app: &mut App, cx: &mut Cx) {
    open_window(app, cx, WindowSlot::History, "Usage History", 960.0, 560.0);
}

fn open_connect(app: &mut App, cx: &mut Cx) {
    open_window(app, cx, WindowSlot::Connect, "Connect to gateway", 360.0, 520.0);
}

pub fn start(cx: &mut Cx) {
    let app = cx.new(App::load());
    app.update(cx, |a, _| a.me = Some(app));
    let id = cx.status_item(
        StatusItem::new().symbol("chart.bar.fill", "Tally").system_menu(),
        move |cx, id| cx.new(Panel { app, id, model_sort: 0, session_period: DateRange::Month }),
    );
    app.update(cx, |a, cx| a.arm(id, cx));
    cx.on_status_item_popover(id, &app, |a, open, _| {
        if open && a.phase() == Screen::Live && a.layout == Layout::Compact && a.should_alert() {
            a.layout = Layout::Alert;
        }
    });
    cx.on_open_urls(&app, |a, urls, cx| {
        let mut connect = false;
        for url in urls {
            if url.to_ascii_lowercase().starts_with("tally://connect") {
                connect = true;
            }
            a.handle_url(url, cx);
        }
        if connect {
            open_connect(a, cx);
        }
    });
    cx.menus(vec![
        Menu::new("Tally")
            .item("Settings…", "cmd-,", &app, |a, _, cx| open_settings(a, cx))
            .item("Usage History", "", &app, |a, _, cx| open_history(a, cx))
            .item("Connect to Gateway", "", &app, |a, _, cx| open_connect(a, cx))
            .separator()
            .standard("Quit", "cmd-q", "terminate:"),
        Menu::edit(),
        Menu::window(),
    ]);
}
