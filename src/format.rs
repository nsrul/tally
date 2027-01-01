//! Display money. Gateway costs stay in USD. The rate only changes what is shown.

pub struct Currency {
    pub code: &'static str,
    pub name: &'static str,
    pub symbol: &'static str,
}

pub const CURRENCIES: &[Currency] = &[
    Currency { code: "USD", name: "US Dollar", symbol: "$" },
    Currency { code: "AUD", name: "Australian Dollar", symbol: "A$" },
    Currency { code: "CAD", name: "Canadian Dollar", symbol: "CA$" },
    Currency { code: "CHF", name: "Swiss Franc", symbol: "CHF " },
    Currency { code: "EUR", name: "Euro", symbol: "€" },
    Currency { code: "GBP", name: "British Pound", symbol: "£" },
    Currency { code: "INR", name: "Indian Rupee", symbol: "₹" },
    Currency { code: "JPY", name: "Japanese Yen", symbol: "¥" },
    Currency { code: "SGD", name: "Singapore Dollar", symbol: "S$" },
];

pub fn rate(code: &str, units_per_usd: f64) -> f64 {
    if code == "USD" || units_per_usd <= 0.0 { 1.0 } else { units_per_usd }
}

pub fn money(value: f64, digits: usize, code: &str) -> String {
    let symbol = CURRENCIES.iter().find(|c| c.code == code).map(|c| c.symbol).unwrap_or("");
    let shown = format_amount(value, digits);
    if symbol.is_empty() {
        format!("{code} {shown}")
    } else if value.is_sign_negative() {
        format!("-{symbol}{}", format_amount(value.abs(), digits))
    } else {
        format!("{symbol}{shown}")
    }
}

pub fn money_compact(value: f64, code: &str) -> String {
    let digits = if value.is_finite() && value.round() == value { 0 } else { 2 };
    money(value, digits, code)
}

fn format_amount(value: f64, digits: usize) -> String {
    if !value.is_finite() {
        return "0".into();
    }
    let scale = 10_f64.powi(digits as i32);
    let rounded = (value * scale).round() / scale;
    let text = format!("{rounded:.digits$}");
    let (sign, body) = text.strip_prefix('-').map(|b| ("-", b)).unwrap_or(("", text.as_str()));
    let (whole, frac) = body.split_once('.').map(|(w, f)| (w, Some(f))).unwrap_or((body, None));
    let mut grouped = String::new();
    for (i, ch) in whole.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let whole: String = grouped.chars().rev().collect();
    match frac {
        Some(frac) => format!("{sign}{whole}.{frac}"),
        None => format!("{sign}{whole}"),
    }
}

pub fn tokens(value: i64) -> String {
    let absolute = value.unsigned_abs();
    if absolute >= 1_000_000 {
        let scaled = value as f64 / 1_000_000.0;
        return if scaled.abs() >= 10.0 { format!("{scaled:.0}M") } else { format!("{scaled:.1}M") };
    }
    if absolute >= 1_000 {
        let scaled = value as f64 / 1_000.0;
        return if scaled.abs() >= 10.0 { format!("{scaled:.0}K") } else { format!("{scaled:.1}K") };
    }
    count(value)
}

pub fn count(value: i64) -> String {
    let negative = value < 0;
    let body = value.unsigned_abs().to_string();
    let mut grouped = String::new();
    for (i, ch) in body.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let grouped: String = grouped.chars().rev().collect();
    if negative { format!("-{grouped}") } else { grouped }
}

pub fn percent(fraction: f64) -> String {
    format!("{}%", (fraction * 100.0).round() as i64)
}

pub fn labels() -> Vec<String> {
    CURRENCIES.iter().map(|c| format!("{} · {}", c.name, c.symbol.trim())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_ignores_usd_and_a_zero_rate() {
        assert_eq!(rate("USD", 90.0), 1.0);
        assert_eq!(rate("INR", 90.0), 90.0);
        assert_eq!(rate("EUR", 0.0), 1.0);
        assert!(money(1.0, 0, "INR").contains('₹'));
        assert!(money(1.0, 0, "EUR").contains('€'));
        assert_eq!(money_compact(25.0, "USD"), "$25");
        assert_eq!(money_compact(1.5, "USD"), "$1.50");
        assert_eq!(CURRENCIES[0].code, "USD");
    }
}
