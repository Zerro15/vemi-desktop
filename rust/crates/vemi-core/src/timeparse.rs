//! Russian date/time parsing (ported from the archived M0 `timeparse`, adapted to UTC).
//!
//! Three classes of expressions:
//! - **absolute:** `15:00`, `21.10.2026`, «в пять», «пол шестого», «двадцать первого октября»;
//! - **abstract:** «завтра», «в четверг», «на выходных», «до пятницы», «через 2 часа»;
//! - **fuzzy dayparts:** «утром», «вечером» (set a default time of day).
//!
//! AM/PM ambiguity is resolved to the **nearest future** relative to `now`; when several
//! resolutions exist they are returned in `alternatives` with `ambiguous = true`.
//! This module is pure and I/O-free.

use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, Timelike, Utc, Weekday};

/// Inclusive date range (e.g. a weekend).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateRange {
    /// Start (inclusive).
    pub start: NaiveDate,
    /// End (inclusive).
    pub end: NaiveDate,
}

/// Part of the day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Daypart {
    /// Morning.
    Morning,
    /// Day.
    Day,
    /// Evening.
    Evening,
    /// Night.
    Night,
}

/// Role of the matched expression in the sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    /// «в 15:00», «завтра» — a point in time.
    At,
    /// «до пятницы», «к понедельнику» — a deadline.
    Deadline,
    /// «через 2 часа» — an offset from now.
    Relative,
}

/// A matched time expression.
#[derive(Debug, Clone, PartialEq)]
pub struct TimeMatch {
    /// Date, if determined.
    pub date: Option<NaiveDate>,
    /// Date range (e.g. a weekend).
    pub period: Option<DateRange>,
    /// Time of day, if recognized.
    pub time: Option<NaiveTime>,
    /// Daypart («утром», «вечером»).
    pub daypart: Option<Daypart>,
    /// Role in the sentence.
    pub kind: MatchKind,
    /// Whether the time is ambiguous (a user choice is needed).
    pub ambiguous: bool,
    /// Alternative resolutions when ambiguous (e.g. 08:00 and 20:00).
    pub alternatives: Vec<DateTime<Utc>>,
    /// The resolved instant, if computable.
    pub resolved: Option<DateTime<Utc>>,
    /// Raw source text (for evidence).
    pub raw: String,
    /// Indices of the tokens (into [`tokenize_pairs`] output) that form the time
    /// expression, including the marker that introduces it («в», «к», «до», «на»).
    /// Used to strip the time from a derived action title.
    pub consumed: Vec<usize>,
    /// Whether the time is anchored to something concrete — an hour, a weekday, a
    /// calendar date, a weekend or a relative offset — rather than only a relative
    /// day («сегодня», «завтра», «послезавтра»).
    pub specific: bool,
}

/// Parse context.
pub struct ParseContext {
    /// "Now" — the reference point for relative and ambiguous dates.
    pub now: DateTime<Utc>,
}

impl ParseContext {
    /// Context with a given "now".
    pub fn new(now: DateTime<Utc>) -> Self {
        Self { now }
    }
}

/// Find a time expression in the text.
pub fn parse(text: &str, ctx: &ParseContext) -> Option<TimeMatch> {
    let toks = tokenize(text);
    if toks.is_empty() {
        return None;
    }
    let now = ctx.now;
    let today = now.date_naive();
    let raw = text.trim().to_string();

    if let Some((dt, consumed)) = find_relative_offset(&toks, now) {
        return Some(TimeMatch {
            date: Some(dt.date_naive()),
            period: None,
            time: Some(dt.time()),
            daypart: None,
            kind: MatchKind::Relative,
            ambiguous: false,
            alternatives: vec![],
            resolved: Some(dt),
            raw,
            consumed,
            specific: true,
        });
    }

    let explicit = find_explicit_date(&toks, today);
    let relative = if explicit.is_none() {
        find_relative_day(&toks, today)
    } else {
        None
    };
    let weekday = if explicit.is_none() && relative.is_none() {
        find_weekday_date(&toks, today)
    } else {
        None
    };
    let date = explicit
        .as_ref()
        .map(|(d, _)| *d)
        .or_else(|| relative.as_ref().map(|(d, _)| *d))
        .or_else(|| weekday.as_ref().map(|(d, _)| *d));
    let period = find_weekend(&toks, today);
    let time = find_time(&toks);
    let daypart = find_daypart(&toks);

    if date.is_none() && period.is_none() && time.is_none() && daypart.is_none() {
        return None;
    }

    let mut consumed: Vec<usize> = Vec::new();
    for indices in [
        explicit.as_ref().map(|(_, i)| i.clone()),
        relative.as_ref().map(|(_, i)| vec![*i]),
        weekday.as_ref().map(|(_, i)| vec![*i]),
        period.as_ref().map(|(_, i)| vec![*i]),
        time.as_ref().map(|(_, _, i)| i.clone()),
        daypart.as_ref().map(|(_, i)| vec![*i]),
    ]
    .into_iter()
    .flatten()
    {
        consumed.extend(indices);
    }
    // The marker that introduces the expression belongs to it too: «в четверг»,
    // «до пятницы», «на выходных». «через …» is already captured as a whole.
    let markers: Vec<usize> = consumed
        .iter()
        .filter(|&&j| j > 0 && matches!(toks[j - 1].as_str(), "в" | "к" | "до" | "на"))
        .map(|&j| j - 1)
        .collect();
    consumed.extend(markers);
    consumed.sort_unstable();
    consumed.dedup();

    let kind = if toks.iter().any(|t| t == "до" || t == "к") {
        MatchKind::Deadline
    } else {
        MatchKind::At
    };

    let (time_value, time_explicit) = match time {
        Some((t, explicit, _)) => (Some(t), explicit),
        None => (None, false),
    };
    let daypart_value = daypart.map(|(d, _)| d);

    let (resolved, ambiguous, alternatives) = match (date, time_value) {
        (Some(d), Some(t)) => resolve(d, t.hour(), t.minute(), daypart_value, time_explicit, now),
        (None, Some(t)) => resolve(
            today,
            t.hour(),
            t.minute(),
            daypart_value,
            time_explicit,
            now,
        ),
        _ => (None, false, vec![]),
    };

    let specific =
        time_value.is_some() || period.is_some() || explicit.is_some() || weekday.is_some();

    Some(TimeMatch {
        date,
        period: period.map(|(p, _)| p),
        time: time_value,
        daypart: daypart_value,
        kind,
        ambiguous,
        alternatives,
        resolved,
        raw,
        consumed,
        specific,
    })
}

/// Re-evaluate the calendar-relative portion of a task deadline using its local day.
pub(crate) fn task_calendar_deadline(
    parsed: &TimeMatch,
    utc_today: NaiveDate,
    task_today: NaiveDate,
) -> Option<NaiveDate> {
    if task_today == utc_today {
        return parsed.period.map(|period| period.end).or(parsed.date);
    }

    let toks = tokenize(&parsed.raw);
    if parsed.period.is_some() {
        return find_weekend(&toks, task_today).map(|(period, _)| period.end);
    }
    // Keep the existing interpretation of explicit dates, including those without a year.
    if find_explicit_date(&toks, utc_today).is_some() {
        return parsed.date;
    }
    find_relative_day(&toks, task_today)
        .or_else(|| find_weekday_date(&toks, task_today))
        .map(|(date, _)| date)
}

/// Convenience wrapper: parse with an explicit "now".
pub fn parse_at(text: &str, now: DateTime<Utc>) -> Option<TimeMatch> {
    parse(text, &ParseContext::new(now))
}

// --- Tokenization ----------------------------------------------------------

/// Split text into `(original, normalized)` tokens using the same rules as [`parse`].
///
/// The normalized token (lowercase) is used for matching; the original preserves the
/// author's case so a derived title can be shown as written.
pub fn tokenize_pairs(text: &str) -> Vec<(String, String)> {
    text.split_whitespace()
        .map(|w| {
            let trimmed = w.trim_matches(|c: char| {
                !c.is_alphanumeric() && c != '.' && c != ':' && c != '/' && c != '-'
            });
            (trimmed.to_string(), trimmed.to_lowercase())
        })
        .filter(|(original, _)| !original.is_empty())
        .collect()
}

fn tokenize(text: &str) -> Vec<String> {
    tokenize_pairs(text)
        .into_iter()
        .map(|(_, normalized)| normalized)
        .collect()
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

fn parse_hhmm(s: &str) -> Option<(u32, u32)> {
    let (h, m) = s.split_once(':')?;
    if !is_digits(h) || !is_digits(m) {
        return None;
    }
    let h: u32 = h.parse().ok()?;
    let m: u32 = m.parse().ok()?;
    if h < 24 && m < 60 { Some((h, m)) } else { None }
}

fn parse_dmy(s: &str, default_year: i32) -> Option<NaiveDate> {
    let parts: Vec<&str> = s.split(['.', '/']).collect();
    if parts.len() < 2 || parts.len() > 3 || !parts.iter().all(|p| is_digits(p)) {
        return None;
    }
    let d: u32 = parts[0].parse().ok()?;
    let m: u32 = parts[1].parse().ok()?;
    let y: i32 = if parts.len() == 3 {
        let raw: u32 = parts[2].parse().ok()?;
        if raw < 100 {
            2000 + raw as i32
        } else {
            raw as i32
        }
    } else {
        default_year
    };
    NaiveDate::from_ymd_opt(y, m, d)
}

// --- Dictionaries ----------------------------------------------------------

fn cardinal(w: &str) -> Option<u32> {
    Some(match w {
        "ноль" | "нуль" => 0,
        "один" | "одна" => 1,
        "два" | "две" => 2,
        "три" => 3,
        "четыре" => 4,
        "пять" => 5,
        "шесть" => 6,
        "семь" => 7,
        "восемь" => 8,
        "девять" => 9,
        "десять" => 10,
        "одиннадцать" => 11,
        "двенадцать" => 12,
        "тринадцать" => 13,
        "четырнадцать" => 14,
        "пятнадцать" => 15,
        "шестнадцать" => 16,
        "семнадцать" => 17,
        "восемнадцать" => 18,
        "девятнадцать" => 19,
        "двадцать" => 20,
        "тридцать" => 30,
        "сорок" => 40,
        "пятьдесят" => 50,
        _ => return None,
    })
}

fn tens_word(w: &str) -> Option<u32> {
    match w {
        "двадцать" => Some(20),
        "тридцать" => Some(30),
        _ => None,
    }
}

/// Ordinal in the genitive case («первого», «десятого», «двадцатого»).
fn ordinal_gen(w: &str) -> Option<u32> {
    Some(match w {
        "первого" => 1,
        "второго" => 2,
        "третьего" => 3,
        "четвёртого" | "четвертого" => 4,
        "пятого" => 5,
        "шестого" => 6,
        "седьмого" => 7,
        "восьмого" => 8,
        "девятого" => 9,
        "десятого" => 10,
        "одиннадцатого" => 11,
        "двенадцатого" => 12,
        "тринадцатого" => 13,
        "четырнадцатого" => 14,
        "пятнадцатого" => 15,
        "шестнадцатого" => 16,
        "семнадцатого" => 17,
        "восемнадцатого" => 18,
        "девятнадцатого" => 19,
        "двадцатого" => 20,
        "тридцатого" => 30,
        _ => return None,
    })
}

/// Ordinal in the nominative case («первое», «двадцатое»).
fn ordinal_nom(w: &str) -> Option<u32> {
    Some(match w {
        "первое" => 1,
        "второе" => 2,
        "третье" => 3,
        "четвёртое" | "четвертое" => 4,
        "пятое" => 5,
        "шестое" => 6,
        "седьмое" => 7,
        "восьмое" => 8,
        "девятое" => 9,
        "десятое" => 10,
        "одиннадцатое" => 11,
        "двенадцатое" => 12,
        "тринадцатое" => 13,
        "четырнадцатое" => 14,
        "пятнадцатое" => 15,
        "шестнадцатое" => 16,
        "семнадцатое" => 17,
        "восемнадцатое" => 18,
        "девятнадцатое" => 19,
        "двадцатое" => 20,
        "тридцатое" => 30,
        _ => return None,
    })
}

/// Strip a case suffix from a numeral: «21-го» → «21».
fn strip_ord_suffix(t: &str) -> &str {
    t.strip_suffix("-го")
        .or_else(|| t.strip_suffix("-ое"))
        .or_else(|| t.strip_suffix("-е"))
        .unwrap_or(t)
}

fn month_gen(w: &str) -> Option<u32> {
    Some(match w {
        "января" => 1,
        "февраля" => 2,
        "марта" => 3,
        "апреля" => 4,
        "мая" => 5,
        "июня" => 6,
        "июля" => 7,
        "августа" => 8,
        "сентября" => 9,
        "октября" => 10,
        "ноября" => 11,
        "декабря" => 12,
        _ => return None,
    })
}

fn weekday_of(w: &str) -> Option<Weekday> {
    Some(match w {
        "понедельник" | "понедельника" | "понедельнику" | "пн" => {
            Weekday::Mon
        }
        "вторник" | "вторника" | "вторнику" | "вт" => Weekday::Tue,
        "среда" | "среду" | "среды" | "ср" => Weekday::Wed,
        "четверг" | "четверга" | "четвергу" | "чт" => Weekday::Thu,
        "пятница" | "пятницу" | "пятницы" | "пятнице" | "пт" => {
            Weekday::Fri
        }
        "суббота" | "субботу" | "субботы" | "сб" => Weekday::Sat,
        "воскресенье" | "воскресенья" | "вс" => Weekday::Sun,
        _ => return None,
    })
}

// --- Component lookup ------------------------------------------------------

fn next_weekday(from: NaiveDate, wd: Weekday) -> NaiveDate {
    let cur = from.weekday().num_days_from_monday() as i64;
    let tgt = wd.num_days_from_monday() as i64;
    from + Duration::days((tgt - cur).rem_euclid(7))
}

/// Day number written before a month, with how many tokens it occupies (`1` or `2`).
fn day_number_before(toks: &[String], month_idx: usize) -> Option<(u32, usize)> {
    let prev = strip_ord_suffix(&toks[month_idx - 1]);
    if is_digits(prev) {
        let d: u32 = prev.parse().ok()?;
        return (1..=31).contains(&d).then_some((d, 1));
    }
    let unit = ordinal_gen(prev).or_else(|| ordinal_nom(prev))?;
    if month_idx >= 2
        && let Some(tens) = tens_word(strip_ord_suffix(&toks[month_idx - 2]))
    {
        let v = tens + unit;
        return (1..=31).contains(&v).then_some((v, 2));
    }
    (1..=31).contains(&unit).then_some((unit, 1))
}

fn find_explicit_date(toks: &[String], today: NaiveDate) -> Option<(NaiveDate, Vec<usize>)> {
    for (i, t) in toks.iter().enumerate() {
        if let Some(d) = parse_dmy(t, today.year()) {
            return Some((d, vec![i]));
        }
        if let Some(m) = month_gen(t)
            && i > 0
            && let Some((day, before)) = day_number_before(toks, i)
            && let Some(d) = NaiveDate::from_ymd_opt(today.year(), m, day)
        {
            let mut indices = vec![i - 1, i];
            if before == 2 {
                indices.push(i - 2);
            }
            let d = if d < today {
                NaiveDate::from_ymd_opt(today.year() + 1, m, day).unwrap_or(d)
            } else {
                d
            };
            return Some((d, indices));
        }
    }
    None
}

fn find_relative_day(toks: &[String], today: NaiveDate) -> Option<(NaiveDate, usize)> {
    for (word, days) in [("послезавтра", 2), ("завтра", 1), ("сегодня", 0)]
    {
        if let Some(i) = toks.iter().position(|t| t == word) {
            return Some((today + Duration::days(days), i));
        }
    }
    None
}

fn find_weekday_date(toks: &[String], today: NaiveDate) -> Option<(NaiveDate, usize)> {
    toks.iter()
        .enumerate()
        .find_map(|(i, t)| weekday_of(t).map(|wd| (next_weekday(today, wd), i)))
}

fn find_weekend(toks: &[String], today: NaiveDate) -> Option<(DateRange, usize)> {
    let i = toks
        .iter()
        .position(|t| t == "выходных" || t == "выходные" || t == "выходной")?;
    let sat = next_weekday(today, Weekday::Sat);
    Some((
        DateRange {
            start: sat,
            end: sat + Duration::days(1),
        },
        i,
    ))
}

fn find_time(toks: &[String]) -> Option<(NaiveTime, bool, Vec<usize>)> {
    for (i, t) in toks.iter().enumerate() {
        if let Some((h, m)) = parse_hhmm(t) {
            return NaiveTime::from_hms_opt(h, m, 0).map(|tm| (tm, true, vec![i]));
        }
        // «полдень»/«полночь» — unambiguous points.
        if t == "полдень" {
            return NaiveTime::from_hms_opt(12, 0, 0).map(|tm| (tm, true, vec![i]));
        }
        if t == "полночь" {
            return NaiveTime::from_hms_opt(0, 0, 0).map(|tm| (tm, true, vec![i]));
        }
        if t == "пол"
            && let Some(o) = toks
                .get(i + 1)
                .and_then(|x| ordinal_gen(strip_ord_suffix(x)))
            && o >= 1
        {
            return NaiveTime::from_hms_opt(o - 1, 30, 0).map(|tm| (tm, false, vec![i, i + 1]));
        }
        if t == "четверть"
            && let Some(o) = toks
                .get(i + 1)
                .and_then(|x| ordinal_gen(strip_ord_suffix(x)))
            && o >= 1
        {
            return NaiveTime::from_hms_opt(o - 1, 15, 0).map(|tm| (tm, false, vec![i, i + 1]));
        }

        let next_is_date = toks
            .get(i + 1)
            .is_some_and(|n| ordinal_gen(strip_ord_suffix(n)).is_some() || month_gen(n).is_some());
        // A number/word counts as time only with the marker «в»/«к».
        // Otherwise «пришли 2 документа» became 02:00.
        let marked = i > 0 && matches!(toks[i - 1].as_str(), "в" | "к");

        // «в час» — one o'clock (marker required, else «час» is a unit in «через час»).
        if t == "час" && marked {
            return NaiveTime::from_hms_opt(1, 0, 0).map(|tm| (tm, false, vec![i - 1, i]));
        }

        if is_digits(t) && !next_is_date {
            if marked
                && let Ok(h) = t.parse::<u32>()
                && let Some(tm) = NaiveTime::from_hms_opt(h, 0, 0)
            {
                return Some((tm, false, vec![i - 1, i]));
            }
            continue;
        }

        if let Some(h) = cardinal(t) {
            if next_is_date || h >= 24 {
                continue;
            }
            // «четыре пятьдесят» — hours and minutes in a row, no marker needed.
            if let Some(m) = toks.get(i + 1).and_then(|x| cardinal(x))
                && m < 60
                && let Some(tm) = NaiveTime::from_hms_opt(h, m, 0)
            {
                let mut indices = vec![i, i + 1];
                if marked {
                    indices.push(i - 1);
                }
                return Some((tm, false, indices));
            }
            if marked && let Some(tm) = NaiveTime::from_hms_opt(h, 0, 0) {
                return Some((tm, false, vec![i - 1, i]));
            }
            continue;
        }
    }
    None
}

fn find_daypart(toks: &[String]) -> Option<(Daypart, usize)> {
    for (i, t) in toks.iter().enumerate() {
        let daypart = match t.as_str() {
            "утром" | "утра" => Daypart::Morning,
            "днём" | "днем" => Daypart::Day,
            "вечером" | "вечера" => Daypart::Evening,
            "ночью" | "ночи" => Daypart::Night,
            _ => continue,
        };
        return Some((daypart, i));
    }
    None
}

fn find_relative_offset(
    toks: &[String],
    now: DateTime<Utc>,
) -> Option<(DateTime<Utc>, Vec<usize>)> {
    let idx = toks.iter().position(|t| t == "через")?;
    let a = toks.get(idx + 1)?;

    let (n, unit, mut consumed): (i64, &str, Vec<usize>) = if a == "полчаса" {
        (30, "минут", vec![idx, idx + 1])
    } else if let Some(v) = cardinal(a) {
        (
            v as i64,
            toks.get(idx + 2)?.as_str(),
            vec![idx, idx + 1, idx + 2],
        )
    } else if is_digits(a) {
        (
            a.parse().ok()?,
            toks.get(idx + 2)?.as_str(),
            vec![idx, idx + 1, idx + 2],
        )
    } else {
        (1, a.as_str(), vec![idx, idx + 1])
    };

    let resolved = if unit.starts_with("минут") {
        now + Duration::minutes(n)
    } else if unit.starts_with("час") {
        now + Duration::hours(n)
    } else if unit.starts_with("день")
        || unit.starts_with("дня")
        || unit.starts_with("дней")
        || unit.starts_with("сут")
    {
        now + Duration::days(n)
    } else if unit.starts_with("недел") {
        now + Duration::weeks(n)
    } else {
        return None;
    };
    consumed.sort_unstable();
    consumed.dedup();
    Some((resolved, consumed))
}

// --- AM/PM resolution ------------------------------------------------------

/// A UTC instant for the given date/hour/minute.
///
/// Returns `None` only for an out-of-range time.
pub fn utc_at(date: NaiveDate, hour: u32, minute: u32) -> Option<DateTime<Utc>> {
    Some(date.and_hms_opt(hour, minute, 0)?.and_utc())
}

fn resolve(
    base: NaiveDate,
    h: u32,
    m: u32,
    daypart: Option<Daypart>,
    explicit: bool,
    now: DateTime<Utc>,
) -> (Option<DateTime<Utc>>, bool, Vec<DateTime<Utc>>) {
    if explicit || h >= 12 {
        return (utc_at(base, h, m), false, vec![]);
    }

    if let Some(dp) = daypart {
        let hh = match dp {
            Daypart::Morning => h,
            Daypart::Day => {
                if h < 6 {
                    h + 12
                } else {
                    h
                }
            }
            Daypart::Evening => h + 12,
            Daypart::Night => {
                if h < 6 {
                    h
                } else {
                    h + 12
                }
            }
        };
        return (utc_at(base, hh, m), false, vec![]);
    }

    let (Some(am), Some(pm)) = (utc_at(base, h, m), utc_at(base, h + 12, m)) else {
        return (None, false, vec![]);
    };
    let future: Vec<DateTime<Utc>> = [am, pm].into_iter().filter(|x| *x > now).collect();

    match future.len() {
        0 => {
            let tomorrow = base + Duration::days(1);
            match (utc_at(tomorrow, h, m), utc_at(tomorrow, h + 12, m)) {
                (Some(a), Some(b)) => {
                    let (primary, other) = if a <= b { (a, b) } else { (b, a) };
                    (Some(primary), true, vec![other])
                }
                _ => (None, false, vec![]),
            }
        }
        1 => (Some(future[0]), false, vec![]),
        _ => {
            let (primary, other) = if future[0] <= future[1] {
                (future[0], future[1])
            } else {
                (future[1], future[0])
            };
            (Some(primary), true, vec![other])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monday, 28 September 2026, 13:00 UTC.
    fn now() -> DateTime<Utc> {
        NaiveDate::from_ymd_opt(2026, 9, 28)
            .unwrap()
            .and_hms_opt(13, 0, 0)
            .unwrap()
            .and_utc()
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn relative_day_tomorrow() {
        let m = parse_at("напомни завтра купить кофе", now()).unwrap();
        assert_eq!(m.date, Some(d(2026, 9, 29)));
    }

    #[test]
    fn abstract_weekday() {
        let m = parse_at("встреча в четверг", now()).unwrap();
        assert_eq!(m.date, Some(d(2026, 10, 1)));
    }

    #[test]
    fn abstract_weekend_is_range() {
        let m = parse_at("на выходных поехать за город", now()).unwrap();
        let p = m.period.unwrap();
        assert_eq!((p.start, p.end), (d(2026, 10, 3), d(2026, 10, 4)));
    }

    #[test]
    fn deadline_by_friday() {
        let m = parse_at("скинь отчёт до пятницы", now()).unwrap();
        assert_eq!(m.kind, MatchKind::Deadline);
        assert_eq!(m.date, Some(d(2026, 10, 2)));
    }

    #[test]
    fn ordinal_day_with_month() {
        let m = parse_at("встреча двадцать первого октября", now()).unwrap();
        assert_eq!(m.date, Some(d(2026, 10, 21)));
    }

    #[test]
    fn half_to_six_is_0530() {
        let m = parse_at("будильник пол шестого", now()).unwrap();
        assert_eq!(m.time, NaiveTime::from_hms_opt(5, 30, 0));
    }

    #[test]
    fn word_hour_nearest_future() {
        // 13:00 + «в пять» → 17:00 (morning has passed)
        let m = parse_at("встреча в пять", now()).unwrap();
        assert_eq!(m.time, NaiveTime::from_hms_opt(5, 0, 0));
        assert_eq!(m.resolved.unwrap().hour(), 17);
    }

    #[test]
    fn word_minutes_four_fifty() {
        let m = parse_at("в четыре пятьдесят", now()).unwrap();
        assert_eq!(m.time, NaiveTime::from_hms_opt(4, 50, 0));
    }

    #[test]
    fn explicit_date_and_time() {
        let m = parse_at("созвон завтра в 15:00", now()).unwrap();
        assert_eq!(m.date, Some(d(2026, 9, 29)));
        assert_eq!(m.time, NaiveTime::from_hms_opt(15, 0, 0));
        let r = m.resolved.unwrap();
        assert_eq!((r.hour(), r.minute()), (15, 0));
        assert!(!m.ambiguous);
    }

    #[test]
    fn digit_hour_evening() {
        // 13:00 + «в 8» → 20:00
        let m = parse_at("созвон в 8", now()).unwrap();
        assert_eq!(m.time, NaiveTime::from_hms_opt(8, 0, 0));
        assert_eq!(m.resolved.unwrap().hour(), 20);
    }

    #[test]
    fn explicit_hhmm_is_unambiguous() {
        let m = parse_at("встреча в четверг в 10:00", now()).unwrap();
        assert_eq!(m.date, Some(d(2026, 10, 1)));
        let r = m.resolved.unwrap();
        assert_eq!((r.hour(), r.minute()), (10, 0));
        assert!(!m.ambiguous, "explicit HH:MM must be unambiguous");
        assert!(m.alternatives.is_empty());
    }

    #[test]
    fn evening_is_late_for_early_night() {
        // 21:00 + «в восемь» → 08:00 next day, alternative 20:00
        let n = d(2026, 9, 28).and_hms_opt(21, 0, 0).unwrap().and_utc();
        let m = parse_at("встреча в восемь", n).unwrap();
        let r = m.resolved.unwrap();
        assert_eq!(r.date_naive(), d(2026, 9, 29));
        assert_eq!(r.hour(), 8);
        assert!(m.ambiguous);
        assert!(!m.alternatives.is_empty());
    }

    #[test]
    fn relative_offset_hours() {
        let m = parse_at("напомни через 2 часа", now()).unwrap();
        assert_eq!(m.kind, MatchKind::Relative);
        assert_eq!(m.resolved.unwrap(), now() + Duration::hours(2));
    }

    #[test]
    fn daypart_evening_biases_afternoon() {
        let m = parse_at("созвон вечером в восемь", now()).unwrap();
        assert_eq!(m.resolved.unwrap().hour(), 20);
        assert!(!m.ambiguous);
    }

    #[test]
    fn no_time_returns_none() {
        assert!(parse_at("просто текст без времени", now()).is_none());
    }

    #[test]
    fn numbers_without_marker_are_not_time() {
        // «2 документа» must not become 02:00.
        assert!(parse_at("пришли 2 документа", now()).is_none());
        assert!(parse_at("у меня 5 задач", now()).is_none());
        // With a marker it is time.
        let m = parse_at("созвон в 8", now()).unwrap();
        assert_eq!(m.time, NaiveTime::from_hms_opt(8, 0, 0));
    }

    #[test]
    fn hour_word_noon_and_midnight() {
        assert_eq!(
            parse_at("позвони в час", now()).unwrap().time,
            NaiveTime::from_hms_opt(1, 0, 0)
        );
        assert_eq!(
            parse_at("в полдень", now()).unwrap().time,
            NaiveTime::from_hms_opt(12, 0, 0)
        );
        assert_eq!(
            parse_at("в полночь", now()).unwrap().time,
            NaiveTime::from_hms_opt(0, 0, 0)
        );
    }

    #[test]
    fn nominative_ordinal_and_dash_suffix() {
        assert_eq!(
            parse_at("первое ноября", now()).unwrap().date,
            Some(d(2026, 11, 1))
        );
        assert_eq!(
            parse_at("21-го октября", now()).unwrap().date,
            Some(d(2026, 10, 21))
        );
    }

    #[test]
    fn consumed_marks_time_expression() {
        let m = parse_at("созвон завтра в 15:00", now()).unwrap();
        assert_eq!(m.consumed, vec![1, 2, 3]);
    }

    #[test]
    fn consumed_includes_deadline_marker() {
        let m = parse_at("скинь отчёт до пятницы", now()).unwrap();
        assert_eq!(m.consumed, vec![2, 3]);
    }

    #[test]
    fn consumed_marks_relative_offset() {
        let m = parse_at("напомни через 2 часа", now()).unwrap();
        assert_eq!(m.consumed, vec![1, 2, 3]);
    }

    #[test]
    fn specific_flag_distinguishes_relative_day() {
        assert!(!parse_at("завтра", now()).unwrap().specific);
        assert!(!parse_at("сегодня вечером", now()).unwrap().specific);
        assert!(parse_at("завтра в 19:00", now()).unwrap().specific);
        assert!(parse_at("в пятницу", now()).unwrap().specific);
        assert!(parse_at("через 2 часа", now()).unwrap().specific);
    }
}
