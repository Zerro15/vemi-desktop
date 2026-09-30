//! Разбор русских дат и времени (M0-4).
//!
//! Три класса выражений:
//! - **абсолютные:** `15:00`, `21.10.2026`, «в пять», «пол шестого», «двадцать первого октября»;
//! - **абстрактные:** «завтра», «в четверг», «на выходных», «до пятницы», «через 2 часа»;
//! - **размытые:** «утром», «вечером» (задают время суток по умолчанию).
//!
//! Неоднозначность (AM/PM) разрешается по **ближайшему будущему** относительно `now`;
//! если вариантов несколько — они возвращаются в `alternatives`, а `ambiguous = true`.

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, Timelike, Weekday};

use crate::model::DateRange;

/// Часть суток.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Daypart {
    /// Утро.
    Morning,
    /// День.
    Day,
    /// Вечер.
    Evening,
    /// Ночь.
    Night,
}

/// Роль найденного времени в предложении.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    /// «в 15:00», «завтра» — момент.
    At,
    /// «до пятницы», «к понедельнику» — дедлайн.
    Deadline,
    /// «через 2 часа» — смещение от текущего момента.
    Relative,
}

/// Найденное выражение времени.
#[derive(Debug, Clone, PartialEq)]
pub struct TimeMatch {
    /// Дата, если определена.
    pub date: Option<NaiveDate>,
    /// Диапазон дат (например, выходные).
    pub period: Option<DateRange>,
    /// Время суток, если распознано.
    pub time: Option<NaiveTime>,
    /// Часть суток («утром», «вечером»).
    pub daypart: Option<Daypart>,
    /// Роль во фразе.
    pub kind: MatchKind,
    /// Неоднозначно ли время (нужен выбор пользователя).
    pub ambiguous: bool,
    /// Альтернативные разрешения при неоднозначности (например, 08:00 и 20:00).
    pub alternatives: Vec<DateTime<Local>>,
    /// Итоговый момент, если удалось вычислить.
    pub resolved: Option<DateTime<Local>>,
    /// Исходный текст (для evidence).
    pub raw: String,
}

/// Контекст разбора.
pub struct ParseContext {
    /// «Сейчас» — относительно него разрешаются относительные и неоднозначные даты.
    pub now: DateTime<Local>,
}

impl ParseContext {
    /// Контекст с заданным «сейчас».
    pub fn new(now: DateTime<Local>) -> Self {
        Self { now }
    }
}

/// Найти выражение времени в тексте.
pub fn parse(text: &str, ctx: &ParseContext) -> Option<TimeMatch> {
    let toks = tokenize(text);
    if toks.is_empty() {
        return None;
    }
    let now = ctx.now;
    let today = now.date_naive();
    let raw = text.trim().to_string();

    if let Some(dt) = find_relative_offset(&toks, now) {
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
        });
    }

    let date = find_explicit_date(&toks, today)
        .or_else(|| find_relative_day(&toks, today))
        .or_else(|| find_weekday_date(&toks, today));
    let period = find_weekend(&toks, today);
    let (time, time_explicit) = match find_time(&toks) {
        Some((t, explicit)) => (Some(t), explicit),
        None => (None, false),
    };
    let daypart = find_daypart(&toks);

    if date.is_none() && period.is_none() && time.is_none() && daypart.is_none() {
        return None;
    }

    let kind = if toks.iter().any(|t| t == "до" || t == "к") {
        MatchKind::Deadline
    } else {
        MatchKind::At
    };

    let (resolved, ambiguous, alternatives) = match (date, time) {
        (Some(d), Some(t)) => resolve(d, t.hour(), t.minute(), daypart, time_explicit, now),
        (None, Some(t)) => resolve(today, t.hour(), t.minute(), daypart, time_explicit, now),
        _ => (None, false, vec![]),
    };

    Some(TimeMatch {
        date,
        period,
        time,
        daypart,
        kind,
        ambiguous,
        alternatives,
        resolved,
        raw,
    })
}

/// Удобная обёртка: разбор с явным «сейчас».
pub fn parse_at(text: &str, now: DateTime<Local>) -> Option<TimeMatch> {
    parse(text, &ParseContext::new(now))
}

// --- Токенизация -----------------------------------------------------------

fn tokenize(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| {
                !c.is_alphanumeric() && c != '.' && c != ':' && c != '/' && c != '-'
            })
            .to_string()
        })
        .filter(|w| !w.is_empty())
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

// --- Словари ---------------------------------------------------------------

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

/// Порядковое числительное в родительном падеже («первого», «десятого», «двадцатого»).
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

/// Порядковое числительное в именительном падеже («первое», «двадцатое»).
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

/// Убрать падежный суффикс у числительного: «21-го» → «21», «первое-» …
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

// --- Поиск компонентов -----------------------------------------------------

fn next_weekday(from: NaiveDate, wd: Weekday) -> NaiveDate {
    let cur = from.weekday().num_days_from_monday() as i64;
    let tgt = wd.num_days_from_monday() as i64;
    from + Duration::days((tgt - cur).rem_euclid(7))
}

fn day_number_before(toks: &[String], month_idx: usize) -> Option<u32> {
    let prev = strip_ord_suffix(&toks[month_idx - 1]);
    if is_digits(prev) {
        let d: u32 = prev.parse().ok()?;
        return (1..=31).contains(&d).then_some(d);
    }
    let unit = ordinal_gen(prev).or_else(|| ordinal_nom(prev))?;
    if month_idx >= 2
        && let Some(tens) = tens_word(strip_ord_suffix(&toks[month_idx - 2]))
    {
        let v = tens + unit;
        return (1..=31).contains(&v).then_some(v);
    }
    (1..=31).contains(&unit).then_some(unit)
}

fn find_explicit_date(toks: &[String], today: NaiveDate) -> Option<NaiveDate> {
    for (i, t) in toks.iter().enumerate() {
        if let Some(d) = parse_dmy(t, today.year()) {
            return Some(d);
        }
        if let Some(m) = month_gen(t)
            && i > 0
            && let Some(day) = day_number_before(toks, i)
            && let Some(d) = NaiveDate::from_ymd_opt(today.year(), m, day)
        {
            return Some(if d < today {
                NaiveDate::from_ymd_opt(today.year() + 1, m, day).unwrap_or(d)
            } else {
                d
            });
        }
    }
    None
}

fn find_relative_day(toks: &[String], today: NaiveDate) -> Option<NaiveDate> {
    if toks.iter().any(|t| t == "послезавтра") {
        return Some(today + Duration::days(2));
    }
    if toks.iter().any(|t| t == "завтра") {
        return Some(today + Duration::days(1));
    }
    if toks.iter().any(|t| t == "сегодня") {
        return Some(today);
    }
    None
}

fn find_weekday_date(toks: &[String], today: NaiveDate) -> Option<NaiveDate> {
    toks.iter()
        .find_map(|t| weekday_of(t))
        .map(|wd| next_weekday(today, wd))
}

fn find_weekend(toks: &[String], today: NaiveDate) -> Option<DateRange> {
    let has = toks
        .iter()
        .any(|t| t == "выходных" || t == "выходные" || t == "выходной");
    has.then(|| {
        let sat = next_weekday(today, Weekday::Sat);
        DateRange {
            start: sat,
            end: sat + Duration::days(1),
        }
    })
}

fn find_time(toks: &[String]) -> Option<(NaiveTime, bool)> {
    for (i, t) in toks.iter().enumerate() {
        if let Some((h, m)) = parse_hhmm(t) {
            return NaiveTime::from_hms_opt(h, m, 0).map(|tm| (tm, true));
        }
        // «полдень»/«полночь» — однозначные моменты.
        if t == "полдень" {
            return NaiveTime::from_hms_opt(12, 0, 0).map(|tm| (tm, true));
        }
        if t == "полночь" {
            return NaiveTime::from_hms_opt(0, 0, 0).map(|tm| (tm, true));
        }
        if t == "пол"
            && let Some(o) = toks
                .get(i + 1)
                .and_then(|x| ordinal_gen(strip_ord_suffix(x)))
            && o >= 1
        {
            return NaiveTime::from_hms_opt(o - 1, 30, 0).map(|tm| (tm, false));
        }
        if t == "четверть"
            && let Some(o) = toks
                .get(i + 1)
                .and_then(|x| ordinal_gen(strip_ord_suffix(x)))
            && o >= 1
        {
            return NaiveTime::from_hms_opt(o - 1, 15, 0).map(|tm| (tm, false));
        }

        let next_is_date = toks
            .get(i + 1)
            .is_some_and(|n| ordinal_gen(strip_ord_suffix(n)).is_some() || month_gen(n).is_some());
        // Число/слово считаем временем только при маркере «в»/«к».
        // Иначе «пришли 2 документа» превращалось в 02:00.
        let marked = i > 0 && matches!(toks[i - 1].as_str(), "в" | "к");

        // «в час» — час дня (маркер обязателен, иначе «час» это единица в «через час»).
        if t == "час" && marked {
            return NaiveTime::from_hms_opt(1, 0, 0).map(|tm| (tm, false));
        }

        if is_digits(t) && !next_is_date {
            if marked
                && let Ok(h) = t.parse::<u32>()
                && let Some(tm) = NaiveTime::from_hms_opt(h, 0, 0)
            {
                return Some((tm, false));
            }
            continue;
        }

        if let Some(h) = cardinal(t) {
            if next_is_date || h >= 24 {
                continue;
            }
            // «четыре пятьдесят» — часы и минуты подряд, маркер не нужен.
            if let Some(m) = toks.get(i + 1).and_then(|x| cardinal(x))
                && m < 60
                && let Some(tm) = NaiveTime::from_hms_opt(h, m, 0)
            {
                return Some((tm, false));
            }
            if marked && let Some(tm) = NaiveTime::from_hms_opt(h, 0, 0) {
                return Some((tm, false));
            }
            continue;
        }
    }
    None
}

fn find_daypart(toks: &[String]) -> Option<Daypart> {
    for t in toks {
        match t.as_str() {
            "утром" | "утра" => return Some(Daypart::Morning),
            "днём" | "днем" => return Some(Daypart::Day),
            "вечером" | "вечера" => return Some(Daypart::Evening),
            "ночью" | "ночи" => return Some(Daypart::Night),
            _ => {}
        }
    }
    None
}

fn find_relative_offset(toks: &[String], now: DateTime<Local>) -> Option<DateTime<Local>> {
    let idx = toks.iter().position(|t| t == "через")?;
    let a = toks.get(idx + 1)?;

    let (n, unit): (i64, &str) = if a == "полчаса" {
        (30, "минут")
    } else if let Some(v) = cardinal(a) {
        (v as i64, toks.get(idx + 2)?.as_str())
    } else if is_digits(a) {
        (a.parse().ok()?, toks.get(idx + 2)?.as_str())
    } else {
        (1, a.as_str())
    };

    if unit.starts_with("минут") {
        Some(now + Duration::minutes(n))
    } else if unit.starts_with("час") {
        Some(now + Duration::hours(n))
    } else if unit.starts_with("день")
        || unit.starts_with("дня")
        || unit.starts_with("дней")
        || unit.starts_with("сут")
    {
        Some(now + Duration::days(n))
    } else if unit.starts_with("недел") {
        Some(now + Duration::weeks(n))
    } else {
        None
    }
}

// --- Разрешение неоднозначности AM/PM --------------------------------------

/// Локальный момент времени.
///
/// Возвращает `None`, если такого локального времени не существует (переход часов
/// на летнее время) — раньше здесь была паника.
pub fn local_at(date: NaiveDate, hour: u32, minute: u32) -> Option<DateTime<Local>> {
    date.and_hms_opt(hour, minute, 0)?
        .and_local_timezone(Local)
        .earliest()
}

fn resolve(
    base: NaiveDate,
    h: u32,
    m: u32,
    daypart: Option<Daypart>,
    explicit: bool,
    now: DateTime<Local>,
) -> (Option<DateTime<Local>>, bool, Vec<DateTime<Local>>) {
    if explicit || h >= 12 {
        return (local_at(base, h, m), false, vec![]);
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
        return (local_at(base, hh, m), false, vec![]);
    }

    let (Some(am), Some(pm)) = (local_at(base, h, m), local_at(base, h + 12, m)) else {
        return (None, false, vec![]);
    };
    let future: Vec<DateTime<Local>> = [am, pm].into_iter().filter(|x| *x > now).collect();

    match future.len() {
        0 => {
            let tomorrow = base + Duration::days(1);
            match (local_at(tomorrow, h, m), local_at(tomorrow, h + 12, m)) {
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

    /// Понедельник, 28 сентября 2026, 13:00.
    fn now() -> DateTime<Local> {
        NaiveDate::from_ymd_opt(2026, 9, 28)
            .unwrap()
            .and_hms_opt(13, 0, 0)
            .unwrap()
            .and_local_timezone(Local)
            .single()
            .unwrap()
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
        // 13:00 + «в пять» → 17:00 (утро прошло)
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
        assert!(!m.ambiguous, "явное HH:MM должно быть однозначным");
        assert!(m.alternatives.is_empty());
    }

    #[test]
    fn evening_is_late_for_early_night() {
        // 21:00 + «в восемь» → 08:00 следующего дня, есть альтернатива 20:00
        let n = d(2026, 9, 28)
            .and_hms_opt(21, 0, 0)
            .unwrap()
            .and_local_timezone(Local)
            .single()
            .unwrap();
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
        // Раньше «2 документа» превращалось в 02:00 — ложное срабатывание.
        assert!(parse_at("пришли 2 документа", now()).is_none());
        assert!(parse_at("у меня 5 задач", now()).is_none());
        // С маркером — это время.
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
}
