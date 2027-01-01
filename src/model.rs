//! Ledger totals. Today follows the day-start setting. The month and the chart follow the local calendar.

use crate::clock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayStart {
    UtcMidnight,
    UtcMorning,
    UtcNoon,
    LocalMidnight,
}

impl DayStart {
    pub fn parse(raw: &str) -> Self {
        match raw {
            "utcMorning" => Self::UtcMorning,
            "utcNoon" => Self::UtcNoon,
            "localMidnight" => Self::LocalMidnight,
            _ => Self::UtcMidnight,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::UtcMidnight => "utcMidnight",
            Self::UtcMorning => "utcMorning",
            Self::UtcNoon => "utcNoon",
            Self::LocalMidnight => "localMidnight",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::UtcMidnight => "00:00 UTC",
            Self::UtcMorning => "06:00 UTC",
            Self::UtcNoon => "12:00 UTC",
            Self::LocalMidnight => "Local midnight",
        }
    }

    pub fn all() -> [Self; 4] {
        [Self::UtcMidnight, Self::UtcMorning, Self::UtcNoon, Self::LocalMidnight]
    }

    fn hour(self) -> u32 {
        match self {
            Self::UtcMorning => 6,
            Self::UtcNoon => 12,
            _ => 0,
        }
    }

    pub fn boundary(self, ts: i64) -> i64 {
        if self == Self::LocalMidnight {
            return clock::local_midnight(ts);
        }
        let (y, m, d, h, _, _) = clock::utc_parts(ts);
        let mut start = clock::utc(y, m, d, self.hour(), 0, 0);
        if ts < start {
            start = clock::utc_add_days(start, -1);
        }
        let _ = h;
        start
    }

    pub fn adding_days(self, count: i32, ts: i64) -> i64 {
        if self == Self::LocalMidnight {
            clock::local_add_days(ts, count)
        } else {
            clock::utc_add_days(ts, count)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BudgetLevel {
    Ok,
    Warning,
    Over,
}

impl BudgetLevel {
    pub fn title(self, period: &str) -> String {
        match self {
            Self::Ok => "On track".into(),
            Self::Warning => format!("Near {period} limit"),
            Self::Over => format!("Over {period} limit"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub id: String,
}

impl Model {
    pub fn new(id: &str) -> Self {
        Self { id: if id.is_empty() { "unknown".into() } else { id.into() } }
    }

    pub fn vendor(&self) -> String {
        let name = self.id.to_ascii_lowercase();
        if name.contains("claude") || name.contains("anthropic") {
            return "Anthropic".into();
        }
        if name.contains("gpt") || name.contains("openai") {
            return "OpenAI".into();
        }
        if name.contains("gemini") || name.contains("google") {
            return "Google".into();
        }
        if let Some((head, _)) = self.id.split_once('/') {
            if !head.is_empty() {
                return head.into();
            }
        }
        "Other".into()
    }

    pub fn color(&self) -> u32 {
        let name = self.id.to_ascii_lowercase();
        if name.contains("haiku") {
            return 0x9E5CF2;
        }
        if name.contains("claude") || name.contains("anthropic") {
            return 0x5C6BF5;
        }
        if name.contains("mini") && (name.contains("gpt") || name.contains("openai")) {
            return 0x008AA0;
        }
        if name.contains("gpt") || name.contains("openai") {
            return 0x008D84;
        }
        if name.contains("gemini") || name.contains("google") {
            return 0xA67400;
        }
        const PALETTE: [u32; 5] = [0x5C6BF5, 0x008D84, 0xA67400, 0x008AA0, 0x9E5CF2];
        let mut hash: i32 = 0;
        for byte in self.id.bytes() {
            hash = hash.wrapping_mul(31).wrapping_add(byte as i32);
        }
        let count = PALETTE.len() as i32;
        PALETTE[hash.rem_euclid(count) as usize]
    }
}

#[derive(Clone, Debug)]
pub struct UsageRequest {
    pub id: i64,
    pub time: i64,
    pub model: Model,
    pub conversation: String,
    pub input: i64,
    pub output: i64,
    pub cost: f64,
    pub status: i64,
    pub request_id: String,
}

impl UsageRequest {
    pub fn is_error(&self) -> bool {
        self.status != 200
    }
}

#[derive(Clone, Debug)]
pub struct ModelTotal {
    pub model: Model,
    pub requests: i64,
    pub cost: f64,
}

impl ModelTotal {
    pub fn per_thousand(&self) -> f64 {
        if self.requests == 0 { 0.0 } else { self.cost / self.requests as f64 * 1000.0 }
    }
}

#[derive(Clone, Debug)]
pub struct ConversationTotal {
    pub name: String,
    pub requests: i64,
    pub model_label: String,
    pub cost: f64,
}

#[derive(Clone, Debug)]
pub struct DailySpend {
    pub date: i64,
    pub amount: f64,
}

#[derive(Clone, Debug)]
pub struct CostDriver {
    pub name: String,
    pub cost: f64,
    pub requests: i64,
    pub model: Model,
}

#[derive(Clone, Debug)]
pub struct Ledger {
    pub snapshot: i64,
    pub today_spend: f64,
    pub month_spend: f64,
    pub projected_month_end: f64,
    pub projection_date: i64,
    pub today_request_count: i64,
    pub today_tokens_in: i64,
    pub today_tokens_out: i64,
    pub top_driver: CostDriver,
    pub month_models: Vec<ModelTotal>,
    pub today_models: Vec<ModelTotal>,
    pub month_conversations: Vec<ConversationTotal>,
    pub daily_spend: Vec<DailySpend>,
    pub requests: Vec<UsageRequest>,
}

impl Ledger {
    pub fn empty(now: i64) -> Self {
        Self::from_requests(Vec::new(), now, DayStart::UtcMidnight)
    }

    pub fn from_requests(mut requests: Vec<UsageRequest>, now: i64, day_start: DayStart) -> Self {
        requests.sort_by(|a, b| b.time.cmp(&a.time));
        for (index, request) in requests.iter_mut().enumerate() {
            request.id = index as i64 + 1;
        }
        let today_start = day_start.boundary(now);
        let today_end = day_start.adding_days(1, today_start);
        let today_rows: Vec<&UsageRequest> = requests.iter().filter(|r| r.time >= today_start && r.time < today_end).collect();
        let month_start = clock::local_month_start(now);
        let month_rows: Vec<&UsageRequest> = requests.iter().filter(|r| r.time >= month_start && r.time <= now).collect();
        let today_spend = sum_cost(&today_rows);
        let month_spend = sum_cost(&month_rows);
        let today_models = model_totals(&today_rows);
        let month_models = model_totals(&month_rows);
        let month_conversations = conversation_totals(&month_rows);
        let mut days = Vec::new();
        let mut cursor = clock::local_midnight(month_start);
        let last = clock::local_midnight(now);
        while cursor <= last {
            let next = clock::local_add_days(cursor, 1);
            let amount = month_rows.iter().filter(|r| r.time >= cursor && r.time < next).fold(0.0, |acc, r| acc + r.cost);
            days.push(DailySpend { date: cursor, amount });
            if next <= cursor {
                break;
            }
            cursor = next;
        }
        let next_month = clock::local_next_month(now);
        let hours_left = ((next_month - now) as f64 / 3600.0).max(0.0);
        let elapsed = (now - today_start) as f64;
        let projected = if today_spend > 0.0 && elapsed > 60.0 {
            month_spend + today_spend / (elapsed / 3600.0) * hours_left
        } else {
            month_spend
        };
        let projection_date = clock::local_month_end_day(now);
        let top_driver = top_driver(&today_rows, &today_models);
        Self {
            snapshot: now,
            today_spend,
            month_spend,
            projected_month_end: projected,
            projection_date,
            today_request_count: today_rows.len() as i64,
            today_tokens_in: today_rows.iter().fold(0, |acc, r| acc + r.input),
            today_tokens_out: today_rows.iter().fold(0, |acc, r| acc + r.output),
            top_driver,
            month_models,
            today_models,
            month_conversations,
            daily_spend: days,
            requests,
        }
    }

    /// Member keys have totals and no request rows. History stays empty on purpose.
    pub fn from_member(member: &crate::gateway::MemberSpend, now: i64, day_start: DayStart) -> Self {
        let today_start = day_start.boundary(now);
        let top_driver = member.today_models.first().map(|row| CostDriver {
            name: row.model.id.clone(),
            cost: row.cost,
            requests: row.requests,
            model: row.model.clone(),
        }).unwrap_or_else(empty_driver);
        Self {
            snapshot: now,
            today_spend: member.today,
            month_spend: member.month,
            projected_month_end: member.month,
            projection_date: clock::local_month_end_day(now),
            today_request_count: member.today_models.iter().fold(0, |acc, row| acc + row.requests),
            today_tokens_in: 0,
            today_tokens_out: 0,
            top_driver,
            month_models: member.month_models.clone(),
            today_models: member.today_models.clone(),
            month_conversations: Vec::new(),
            daily_spend: vec![DailySpend { date: today_start, amount: member.today }],
            requests: Vec::new(),
        }
    }
}

fn empty_driver() -> CostDriver {
    CostDriver { name: "—".into(), cost: 0.0, requests: 0, model: Model::new("unknown") }
}

fn sum_cost(rows: &[&UsageRequest]) -> f64 {
    rows.iter().fold(0.0, |acc, row| acc + row.cost)
}

pub fn model_totals(rows: &[&UsageRequest]) -> Vec<ModelTotal> {
    let mut totals: Vec<ModelTotal> = Vec::new();
    for row in rows {
        if let Some(found) = totals.iter_mut().find(|item| item.model.id == row.model.id) {
            found.requests += 1;
            found.cost += row.cost;
        } else {
            totals.push(ModelTotal { model: row.model.clone(), requests: 1, cost: row.cost });
        }
    }
    totals.sort_by(|a, b| b.cost.partial_cmp(&a.cost).unwrap_or(std::cmp::Ordering::Equal));
    totals
}

pub fn conversation_totals(rows: &[&UsageRequest]) -> Vec<ConversationTotal> {
    let named: Vec<&UsageRequest> = rows.iter().copied().filter(|row| row.conversation != "—").collect();
    let mut names: Vec<&str> = named.iter().map(|row| row.conversation.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    let mut totals: Vec<ConversationTotal> = names.into_iter().map(|name| {
        let matching: Vec<&UsageRequest> = named.iter().copied().filter(|row| row.conversation == name).collect();
        let mut models: Vec<&str> = matching.iter().map(|row| row.model.id.as_str()).collect();
        models.sort_unstable();
        models.dedup();
        ConversationTotal {
            name: name.into(),
            requests: matching.len() as i64,
            model_label: if models.len() == 1 { models[0].into() } else { "mixed".into() },
            cost: sum_cost(&matching),
        }
    }).collect();
    totals.sort_by(|a, b| b.cost.partial_cmp(&a.cost).unwrap_or(std::cmp::Ordering::Equal));
    totals
}

fn top_driver(today: &[&UsageRequest], models: &[ModelTotal]) -> CostDriver {
    let mut best_name = "";
    let mut best_cost = f64::MIN;
    let mut names: Vec<&str> = today.iter().filter(|row| row.conversation != "—").map(|row| row.conversation.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    let mut best_rows: Vec<&UsageRequest> = Vec::new();
    for name in names {
        let rows: Vec<&UsageRequest> = today.iter().copied().filter(|row| row.conversation == name).collect();
        let cost = sum_cost(&rows);
        if cost > best_cost {
            best_cost = cost;
            best_name = name;
            best_rows = rows;
        }
    }
    if !best_rows.is_empty() {
        let model = best_rows.iter().max_by(|a, b| a.cost.partial_cmp(&b.cost).unwrap_or(std::cmp::Ordering::Equal)).map(|row| row.model.clone()).unwrap_or_else(|| Model::new("unknown"));
        return CostDriver { name: best_name.into(), cost: best_cost, requests: best_rows.len() as i64, model };
    }
    if let Some(row) = models.first() {
        return CostDriver { name: row.model.id.clone(), cost: row.cost, requests: row.requests, model: row.model.clone() };
    }
    empty_driver()
}

pub fn level(spent: f64, budget: f64, threshold: f64) -> BudgetLevel {
    if budget <= 0.0 {
        return BudgetLevel::Ok;
    }
    let fraction = spent / budget;
    if fraction >= 1.0 {
        BudgetLevel::Over
    } else if fraction >= threshold {
        BudgetLevel::Warning
    } else {
        BudgetLevel::Ok
    }
}

pub fn worse(left: BudgetLevel, right: BudgetLevel) -> BudgetLevel {
    fn rank(level: BudgetLevel) -> u8 {
        match level {
            BudgetLevel::Ok => 0,
            BudgetLevel::Warning => 1,
            BudgetLevel::Over => 2,
        }
    }
    if rank(right) > rank(left) { right } else { left }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_morning_rolls_back_before_the_hour() {
        let early = clock::utc(2026, 10, 24, 5, 0, 0);
        let before = DayStart::UtcMorning.boundary(early);
        let parts = clock::utc_parts(before);
        assert_eq!((parts.2, parts.3), (23, 6));
        let on_hour = clock::utc(2026, 10, 24, 6, 0, 0);
        let on = DayStart::UtcMorning.boundary(on_hour);
        let parts = clock::utc_parts(on);
        assert_eq!((parts.2, parts.3), (24, 6));
    }
}
