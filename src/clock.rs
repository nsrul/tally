//! Civil time. UTC for spend-log clocks, local for the month the chart already uses.

#[repr(C)]
struct Tm {
    sec: i32,
    min: i32,
    hour: i32,
    mday: i32,
    mon: i32,
    year: i32,
    wday: i32,
    yday: i32,
    isdst: i32,
    gmtoff: i64,
    zone: *const i8,
}

unsafe extern "C" {
    fn gmtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
    fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
    fn timegm(tm: *mut Tm) -> i64;
    fn mktime(tm: *mut Tm) -> i64;
}

fn blank() -> Tm {
    Tm {
        sec: 0,
        min: 0,
        hour: 0,
        mday: 1,
        mon: 0,
        year: 0,
        wday: 0,
        yday: 0,
        isdst: -1,
        gmtoff: 0,
        zone: std::ptr::null(),
    }
}

fn read(ts: i64, utc: bool) -> Tm {
    let mut tm = blank();
    unsafe {
        if utc {
            gmtime_r(&ts, &mut tm);
        } else {
            localtime_r(&ts, &mut tm);
        }
    }
    tm
}

/// Seconds since the Unix epoch for a UTC civil time. Out-of-range fields normalize.
pub fn utc(year: i32, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> i64 {
    let mut tm = blank();
    tm.year = year - 1900;
    tm.mon = month as i32 - 1;
    tm.mday = day as i32;
    tm.hour = hour as i32;
    tm.min = min as i32;
    tm.sec = sec as i32;
    unsafe { timegm(&mut tm) }
}

pub fn utc_parts(ts: i64) -> (i32, u32, u32, u32, u32, u32) {
    let tm = read(ts, true);
    (tm.year + 1900, tm.mon as u32 + 1, tm.mday as u32, tm.hour as u32, tm.min as u32, tm.sec as u32)
}

pub fn local_parts(ts: i64) -> (i32, u32, u32, u32, u32, u32) {
    let tm = read(ts, false);
    (tm.year + 1900, tm.mon as u32 + 1, tm.mday as u32, tm.hour as u32, tm.min as u32, tm.sec as u32)
}

pub fn utc_add_days(ts: i64, days: i32) -> i64 {
    let mut tm = read(ts, true);
    tm.mday += days;
    unsafe { timegm(&mut tm) }
}

pub fn local_add_days(ts: i64, days: i32) -> i64 {
    let mut tm = read(ts, false);
    tm.mday += days;
    tm.isdst = -1;
    unsafe { mktime(&mut tm) }
}

pub fn local_midnight(ts: i64) -> i64 {
    let mut tm = read(ts, false);
    tm.hour = 0;
    tm.min = 0;
    tm.sec = 0;
    tm.isdst = -1;
    unsafe { mktime(&mut tm) }
}

/// First instant of the local calendar month that contains `ts`.
pub fn local_month_start(ts: i64) -> i64 {
    let mut tm = read(ts, false);
    tm.mday = 1;
    tm.hour = 0;
    tm.min = 0;
    tm.sec = 0;
    tm.isdst = -1;
    unsafe { mktime(&mut tm) }
}

pub fn local_month_end_day(ts: i64) -> i64 {
    let start = local_month_start(ts);
    let mut tm = read(start, false);
    tm.mon += 1;
    tm.mday = 0;
    tm.hour = 0;
    tm.min = 0;
    tm.sec = 0;
    tm.isdst = -1;
    unsafe { mktime(&mut tm) }
}

pub fn local_next_month(ts: i64) -> i64 {
    let mut tm = read(local_month_start(ts), false);
    tm.mon += 1;
    tm.isdst = -1;
    unsafe { mktime(&mut tm) }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn clock(ts: i64, seconds: bool) -> String {
    let (_, _, _, h, m, s) = local_parts(ts);
    if seconds {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{h:02}:{m:02}")
    }
}

pub fn day_month(ts: i64) -> String {
    let (_, month, day, _, _, _) = local_parts(ts);
    format!("{day} {}", MONTHS[month as usize - 1])
}

pub fn request_time(ts: i64) -> String {
    format!("{} {}", day_month(ts), clock(ts, true))
}

pub fn day_stamp_local(ts: i64) -> String {
    let (y, m, d, _, _, _) = local_parts(ts);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn stamp_utc(ts: i64) -> String {
    let (y, m, d, h, min, s) = utc_parts(ts);
    format!("{y:04}-{m:02}-{d:02} {h:02}:{min:02}:{s:02}")
}

/// `YYYY-MM-DD HH:MM:SS` in UTC, the spend-log clock. Fractional seconds are refused.
pub fn parse_space_utc(text: &str) -> Option<i64> {
    let mut parts = text.split(' ');
    let day = parts.next()?;
    let clock = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let mut d = day.split('-');
    let year: i32 = d.next()?.parse().ok()?;
    let month: u32 = d.next()?.parse().ok()?;
    let day_n: u32 = d.next()?.parse().ok()?;
    if d.next().is_some() {
        return None;
    }
    let mut c = clock.split(':');
    let hour: u32 = c.next()?.parse().ok()?;
    let min: u32 = c.next()?.parse().ok()?;
    let sec_text = c.next()?;
    if c.next().is_some() || sec_text.contains('.') {
        return None;
    }
    let sec: u32 = sec_text.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day_n) || hour > 23 || min > 59 || sec > 60 {
        return None;
    }
    Some(utc(year, month, day_n, hour, min, sec))
}

/// ISO-8601 with a `Z` or numeric offset. Fractional seconds are kept.
/// shortcut: fractional seconds are accepted. Swift's ISO parser rejected them and stamped those rows as now.
pub fn parse_iso(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.len() < 20 || !text.contains('T') {
        return None;
    }
    let (date, rest) = text.split_once('T')?;
    let mut d = date.split('-');
    let year: i32 = d.next()?.parse().ok()?;
    let month: u32 = d.next()?.parse().ok()?;
    let day: u32 = d.next()?.parse().ok()?;
    if d.next().is_some() {
        return None;
    }
    let (time, offset) = if let Some(stripped) = rest.strip_suffix('Z') {
        (stripped, 0)
    } else if let Some(idx) = rest.rfind(['+', '-']) {
        let (time, off) = rest.split_at(idx);
        (time, parse_offset(off)?)
    } else {
        return None;
    };
    let mut c = time.split(':');
    let hour: u32 = c.next()?.parse().ok()?;
    let min: u32 = c.next()?.parse().ok()?;
    let sec_text = c.next()?;
    if c.next().is_some() {
        return None;
    }
    let sec: f64 = sec_text.parse().ok()?;
    if !sec.is_finite() || !(1..=12).contains(&month) || hour > 23 || min > 59 {
        return None;
    }
    let whole = utc(year, month, day, hour, min, sec.floor() as u32);
    Some(whole - offset + (sec.fract() > 0.5) as i64)
}

fn parse_offset(text: &str) -> Option<i64> {
    let sign: i64 = if text.starts_with('+') { 1 } else if text.starts_with('-') { -1 } else { return None };
    let body = &text[1..];
    let (hour, min) = if let Some((h, m)) = body.split_once(':') {
        (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?)
    } else if body.len() == 4 {
        (body[..2].parse().ok()?, body[2..].parse().ok()?)
    } else if body.len() == 2 {
        (body.parse().ok()?, 0)
    } else {
        return None;
    };
    if !(0..=23).contains(&hour) || !(0..=59).contains(&min) {
        return None;
    }
    Some(sign * (hour * 3600 + min * 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn morning_boundary_sample() {
        let early = utc(2026, 10, 24, 5, 0, 0);
        assert_eq!(utc_parts(early).3, 5);
        assert_eq!(parse_space_utc("2026-10-24 12:00:00"), Some(utc(2026, 10, 24, 12, 0, 0)));
        assert!(parse_space_utc("2026-10-24 12:00:00.133").is_none());
        let iso = parse_iso("2026-10-24T12:00:00Z").unwrap();
        assert_eq!(iso, utc(2026, 10, 24, 12, 0, 0));
        let zoned = parse_iso("2026-10-24T12:00:00+00:00").unwrap();
        assert_eq!(zoned, iso);
    }
}
