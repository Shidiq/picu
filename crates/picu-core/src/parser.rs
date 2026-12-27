//! Turns one line of Indonesian or English into a task: `Kirim nilai besok jam 14 #akademik p1`.
//!
//! The text is split into words and scanned left to right. At each word the longest known
//! phrase wins. Whatever is not recognized stays in the title. When a kind appears twice,
//! the last one counts and the earlier one stays text.

use std::ops::Range;

use chrono::{Datelike, Days, Months, NaiveDate, NaiveDateTime, NaiveTime, Weekday};
use serde::Serialize;

use crate::recurrence::{Freq, Rule, WORKDAYS};

/// Names the parser may resolve `#` and `@` to.
#[derive(Clone, Debug, Default)]
pub struct Context {
    /// `(id, name)` of open projects and areas.
    pub projects: Vec<(String, String)>,
    pub tags: Vec<String>,
    pub priorities: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Date,
    Time,
    Project,
    Tag,
    Priority,
    Recurrence,
}

/// A recognized phrase, in UTF-16 offsets so the UI can highlight it directly.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Token {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parsed {
    pub title: String,
    pub date: Option<NaiveDate>,
    pub time: Option<NaiveTime>,
    pub project: Option<String>,
    pub tags: Vec<String>,
    pub priority: Option<String>,
    pub recurrence: Option<Rule>,
    pub tokens: Vec<Token>,
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Date(NaiveDate),
    Time(NaiveTime),
    Project(String),
    Tag(String),
    Priority(String),
    Recurrence(Rule),
}

impl Value {
    fn kind(&self) -> Kind {
        match self {
            Value::Date(_) => Kind::Date,
            Value::Time(_) => Kind::Time,
            Value::Project(_) => Kind::Project,
            Value::Tag(_) => Kind::Tag,
            Value::Priority(_) => Kind::Priority,
            Value::Recurrence(_) => Kind::Recurrence,
        }
    }
}

struct Word {
    range: Range<usize>,
    /// Lowercase, without trailing punctuation.
    text: String,
}

/// `ignored` lists phrases whose interpretation the user cancelled.
pub fn parse(input: &str, ignored: &[String], now: NaiveDateTime, context: &Context) -> Parsed {
    let words = split(input);
    let blocked = occurrences(input, ignored);
    let mut found: Vec<(Range<usize>, Value)> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let hit = match_at(input, &words, i, now.date(), context).filter(|(count, _)| {
            let range = words[i].range.start..words[i + count - 1].range.end;
            !blocked.iter().any(|b| b.start < range.end && range.start < b.end)
        });
        match hit {
            Some((count, value)) => {
                let range = words[i].range.start..words[i + count - 1].range.end;
                if !matches!(value, Value::Tag(_)) {
                    found.retain(|(_, earlier)| earlier.kind() != value.kind());
                }
                found.push((range, value));
                i += count;
            }
            None => i += 1,
        }
    }

    let mut out = Parsed::default();
    let mut title = String::new();
    let mut at = 0;
    for (range, value) in found {
        title.push_str(&input[at..range.start]);
        at = range.end;
        let utf16 = |byte: usize| input[..byte].encode_utf16().count();
        out.tokens.push(Token { kind: value.kind(), start: utf16(range.start), end: utf16(range.end) });
        match value {
            Value::Date(date) => out.date = Some(date),
            Value::Time(time) => out.time = Some(time),
            Value::Project(id) => out.project = Some(id),
            Value::Tag(tag) if out.tags.contains(&tag) => {}
            Value::Tag(tag) => out.tags.push(tag),
            Value::Priority(priority) => out.priority = Some(priority),
            Value::Recurrence(rule) => out.recurrence = Some(rule),
        }
    }
    title.push_str(&input[at..]);
    out.title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    finish_date(&mut out, now);
    out
}

/// Names that complete the `#` or `@` word at the caret. `start..end` is what they replace.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Suggestions {
    pub start: usize,
    pub end: usize,
    /// Each with its sigil.
    pub names: Vec<String>,
}

pub fn suggest(input: &str, caret: usize, context: &Context) -> Option<Suggestions> {
    let units: Vec<u16> = input.encode_utf16().collect();
    let caret = caret.min(units.len());
    let is_space = |unit: &u16| char::from_u32((*unit).into()).is_some_and(char::is_whitespace);
    let start = units[..caret].iter().rposition(is_space).map_or(0, |at| at + 1);
    let end = units[caret..].iter().position(is_space).map_or(units.len(), |at| caret + at);
    let word = String::from_utf16_lossy(&units[start..end]);
    let (sigil, query) = word.split_at_checked(1)?;
    let names: Vec<&str> = match sigil {
        "#" => context.projects.iter().map(|(_, name)| name.as_str()).collect(),
        "@" => context.tags.iter().map(String::as_str).collect(),
        _ => return None,
    };
    let mut hits = if query.is_empty() { names } else { ranked(query, names.into_iter().map(|n| (n, n))) };
    hits.truncate(6);
    // Nothing left to complete.
    if hits.is_empty() || hits[0].eq_ignore_ascii_case(query) {
        return None;
    }
    Some(Suggestions { start, end, names: hits.into_iter().map(|name| format!("{sigil}{name}")).collect() })
}

/// Fills in the date a time or a repetition implies.
fn finish_date(out: &mut Parsed, now: NaiveDateTime) {
    let passed_today = out.time.is_some_and(|t| t <= now.time());
    let first = now.date() + Days::new(u64::from(passed_today));
    if out.date.is_none() {
        let start = out.recurrence.as_ref().map(|rule| rule.first(first));
        out.date = start.or(out.time.is_some().then_some(first));
    }
}

/// A repetition on its own, as typed in the edit form, or as an RRULE.
pub fn repetition(text: &str) -> Option<Rule> {
    let words = split(text);
    let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    let typed = recurrence(&texts).filter(|(count, _)| *count == texts.len()).map(|(_, rule)| rule);
    typed.or_else(|| text.parse().ok())
}

fn split(input: &str) -> Vec<Word> {
    let mut words = Vec::new();
    let mut start = None;
    for (at, c) in input.char_indices().chain([(input.len(), ' ')]) {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(at),
            (true, Some(from)) => {
                let text = input[from..at].trim_end_matches([',', '.', ';', '!', '?']).to_lowercase();
                words.push(Word { range: from..at, text });
                start = None;
            }
            _ => {}
        }
    }
    words
}

fn occurrences(input: &str, phrases: &[String]) -> Vec<Range<usize>> {
    phrases
        .iter()
        .filter(|p| !p.is_empty())
        .flat_map(|p| input.match_indices(p.as_str()).map(|(at, hit)| at..at + hit.len()))
        .collect()
}

fn match_at(
    input: &str,
    words: &[Word],
    i: usize,
    today: NaiveDate,
    context: &Context,
) -> Option<(usize, Value)> {
    let word = &words[i];
    if word.text.starts_with('#') {
        let names = || context.projects.iter().map(|(id, name)| (id, name.as_str()));
        return named(input, words, i, names).map(|(count, id)| (count, Value::Project(id.clone())));
    }
    if word.text.starts_with('@') {
        let (count, tag) = named(input, words, i, || context.tags.iter().map(|tag| (tag, tag.as_str())))?;
        return Some((count, Value::Tag(tag.clone())));
    }
    if let Some(rank) = ["p1", "p2", "p3"].iter().position(|p| *p == word.text) {
        let name = ["Tinggi", "Sedang", "Rendah"][rank];
        return context.priorities.iter().any(|p| p == name).then(|| (1, Value::Priority(name.into())));
    }
    let texts: Vec<&str> = words[i..].iter().take(12).map(|w| w.text.as_str()).collect();
    let before = i.checked_sub(1).map_or("", |j| words[j].text.as_str());
    recurrence(&texts)
        .map(|(n, rule)| (n, Value::Recurrence(rule)))
        .or_else(|| date(&texts, before, today).map(|(n, d)| (n, Value::Date(d))))
        .or_else(|| time(&texts).map(|(n, t)| (n, Value::Time(t))))
}

// ---- projects and tags ---------------------------------------------------------------

/// A full name after `#` or `@`, spaces included, or a fuzzy match on a single word.
/// Returns how many words it took.
fn named<'a, T, I>(input: &str, words: &[Word], i: usize, names: impl Fn() -> I) -> Option<(usize, T)>
where
    I: Iterator<Item = (T, &'a str)>,
{
    let rest = input[words[i].range.start + 1..].to_lowercase();
    let full = names()
        .filter(|(_, name)| !name.trim().is_empty())
        .filter(|(_, name)| {
            // Only punctuation may be glued to the name, or that text would be lost.
            let after = rest.strip_prefix(&name.to_lowercase());
            after.is_some_and(|r| !r.chars().take_while(|c| !c.is_whitespace()).any(char::is_alphanumeric))
        })
        .max_by_key(|(_, name)| name.len());
    match full {
        Some((item, name)) => Some((name.split_whitespace().count(), item)),
        None => best(&words[i].text[1..], names()).map(|item| (1, item)),
    }
}

fn best<'a, T>(query: &str, names: impl Iterator<Item = (T, &'a str)>) -> Option<T> {
    ranked(query, names).into_iter().next()
}

/// Matches ordered from best to worst. Exact, then prefix, word start, substring, subsequence.
pub fn ranked<'a, T>(query: &str, names: impl Iterator<Item = (T, &'a str)>) -> Vec<T> {
    let squash = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let query = squash(query);
    let mut hits: Vec<_> = names
        .filter_map(|(item, name)| {
            let full = squash(name);
            let mut letters = full.chars();
            let score = if query.is_empty() || full == query {
                0
            } else if full.starts_with(&query) {
                1
            } else if name.split(|c: char| !c.is_alphanumeric()).any(|w| w.to_lowercase().starts_with(&query))
            {
                2
            } else if full.contains(&query) {
                3
            } else if query.chars().count() > 1 && query.chars().all(|c| letters.any(|l| l == c)) {
                4
            } else {
                return None;
            };
            Some((score, full.len(), item))
        })
        .filter(|_| !query.is_empty())
        .collect();
    hits.sort_by_key(|(score, length, _)| (*score, *length));
    hits.into_iter().map(|(_, _, item)| item).collect()
}

// ---- dates ---------------------------------------------------------------------------

fn date(w: &[&str], before: &str, today: NaiveDate) -> Option<(usize, NaiveDate)> {
    let get = |i: usize| w.get(i).copied().unwrap_or("");
    // A preposition belongs to the phrase, so it does not linger in the title.
    if ["on", "pada", "mulai", "starting"].contains(&get(0)) {
        return date(&w[1..], "", today).map(|(n, d)| (n + 1, d));
    }
    if get(0) == "hari"
        && let Some(day) = weekday(get(1))
    {
        let (n, d) = on_weekday(day, get(2), today);
        return Some((n + 1, d));
    }
    let days = |n: u64| today + Days::new(n);
    match (get(0), get(1)) {
        ("hari", "ini") => return Some((2, today)),
        ("today", _) => return Some((1, today)),
        ("besok" | "tomorrow" | "tmr", _) => return Some((1, days(1))),
        ("lusa", _) => return Some((1, days(2))),
        ("minggu", "depan") | ("next", "week") | ("seminggu", "lagi") => return Some((2, days(7))),
        ("bulan", "depan") | ("next", "month") | ("sebulan", "lagi") => {
            return Some((2, today.checked_add_months(Months::new(1))?));
        }
        // "minggu ini", "minggu lalu", "2 minggu" and "minggu ke-3" are weeks, not Sundays.
        ("minggu", "ini" | "lalu") => return None,
        ("minggu", next) if number(before).is_some() || next.starts_with("ke") => return None,
        ("tanggal" | "tgl", day) => return day_of_month(day.parse().ok()?, today).map(|d| (2, d)),
        ("next", day) => return Some((2, following_week(weekday(day)?, today))),
        ("this", day) => return Some((2, upcoming(weekday(day)?, today))),
        ("in", n) => return Some((3, shift(number(n)?, get(2), today)?)),
        _ => {}
    }
    if let Some(day) = weekday(get(0)) {
        return Some(on_weekday(day, get(1), today));
    }
    if let Some(n) = number(get(0))
        && get(2) == "lagi"
    {
        return Some((3, shift(n, get(1), today)?));
    }
    calendar(w, today)
}

fn on_weekday(day: Weekday, next: &str, today: NaiveDate) -> (usize, NaiveDate) {
    match next {
        "depan" => (2, following_week(day, today)),
        "ini" => (2, upcoming(day, today)),
        _ => (1, upcoming(day, today)),
    }
}

/// The next such day after today.
fn upcoming(day: Weekday, today: NaiveDate) -> NaiveDate {
    let ahead = (7 + day.num_days_from_monday() - today.weekday().num_days_from_monday()) % 7;
    today + Days::new(u64::from(if ahead == 0 { 7 } else { ahead }))
}

/// That day in the next calendar week, which starts on Monday.
fn following_week(day: Weekday, today: NaiveDate) -> NaiveDate {
    upcoming(Weekday::Mon, today) + Days::new(u64::from(day.num_days_from_monday()))
}

fn shift(n: u32, unit: &str, today: NaiveDate) -> Option<NaiveDate> {
    match unit {
        "hari" | "day" | "days" => today.checked_add_days(Days::new(n.into())),
        "minggu" | "week" | "weeks" => today.checked_add_days(Days::new(u64::from(n) * 7)),
        "bulan" | "month" | "months" => today.checked_add_months(Months::new(n)),
        _ => None,
    }
}

fn day_of_month(day: u32, today: NaiveDate) -> Option<NaiveDate> {
    (1..=31).contains(&day).then(|| today.iter_days().take(62).find(|d| d.day() == day))?
}

/// `25 des`, `25 desember 2027`, `dec 25`, `25/12`, `25/12/2027`, `2026-12-25`.
/// Without a year, the next such day is meant.
fn calendar(w: &[&str], today: NaiveDate) -> Option<(usize, NaiveDate)> {
    let get = |i: usize| w.get(i).copied().unwrap_or("");
    let digits = |s: &str, max: usize| (s.len() <= max).then(|| s.parse::<u32>().ok())?;
    if let Ok(date) = NaiveDate::parse_from_str(get(0), "%Y-%m-%d") {
        return (date.year() >= 2000).then_some((1, date));
    }
    if let Some((day, rest)) = get(0).split_once('/') {
        let (month, year) = rest.split_once('/').map_or((rest, None), |(m, y)| (m, Some(y)));
        let year = match year {
            Some(y) if y.len() == 4 => Some(y.parse().ok()?),
            Some(_) => return None,
            None => None,
        };
        return Some((1, resolve(digits(day, 2)?, digits(month, 2)?, year, today)?));
    }
    let (day, month) = match (digits(get(0), 2), month(get(1)), month(get(0)), digits(get(1), 2)) {
        (Some(day), Some(month), _, _) | (_, _, Some(month), Some(day)) => (day, month),
        _ => return None,
    };
    let year = get(2).parse::<i32>().ok().filter(|y| (2000..2100).contains(y));
    Some((2 + usize::from(year.is_some()), resolve(day, month, year, today)?))
}

fn resolve(day: u32, month: u32, year: Option<i32>, today: NaiveDate) -> Option<NaiveDate> {
    if let Some(year) = year {
        return NaiveDate::from_ymd_opt(year, month, day);
    }
    // Eight years always include a leap day, even around 2100.
    (today.year()..=today.year() + 8)
        .filter_map(|y| NaiveDate::from_ymd_opt(y, month, day))
        .find(|date| *date >= today)
}

fn weekday(word: &str) -> Option<Weekday> {
    Some(match word {
        "senin" | "monday" | "mon" => Weekday::Mon,
        "selasa" | "tuesday" | "tue" => Weekday::Tue,
        "rabu" | "wednesday" | "wed" => Weekday::Wed,
        "kamis" | "thursday" | "thu" => Weekday::Thu,
        "jumat" | "jum'at" | "jum’at" | "friday" | "fri" => Weekday::Fri,
        "sabtu" | "saturday" | "sat" => Weekday::Sat,
        "minggu" | "ahad" | "sunday" | "sun" => Weekday::Sun,
        _ => return None,
    })
}

fn month(word: &str) -> Option<u32> {
    const NAMES: [&[&str]; 12] = [
        &["jan", "januari", "january"],
        &["feb", "februari", "february"],
        &["mar", "maret", "march"],
        &["apr", "april"],
        &["mei", "may"],
        &["jun", "juni", "june"],
        &["jul", "juli", "july"],
        &["agu", "ags", "agt", "agustus", "aug", "august"],
        &["sep", "sept", "september"],
        &["okt", "oktober", "oct", "october"],
        &["nov", "november"],
        &["des", "desember", "dec", "december"],
    ];
    NAMES.iter().position(|names| names.contains(&word)).map(|i| i as u32 + 1)
}

fn number(word: &str) -> Option<u32> {
    const WORDS: [(&str, &str); 10] = [
        ("satu", "one"),
        ("dua", "two"),
        ("tiga", "three"),
        ("empat", "four"),
        ("lima", "five"),
        ("enam", "six"),
        ("tujuh", "seven"),
        ("delapan", "eight"),
        ("sembilan", "nine"),
        ("sepuluh", "ten"),
    ];
    let named = WORDS.iter().position(|(id, en)| *id == word || *en == word).map(|i| i as u32 + 1);
    named.or_else(|| word.parse().ok().filter(|n| (1..1000).contains(n)))
}

// ---- times ---------------------------------------------------------------------------

fn time(w: &[&str]) -> Option<(usize, NaiveTime)> {
    let get = |i: usize| w.get(i).copied().unwrap_or("");
    if ["jam", "pukul", "pkl"].contains(&get(0)) {
        let (hour, minute) = clock(get(1))?;
        return Some(match part_of_day(hour, minute, get(2)) {
            Some(time) => (3, time),
            None => (2, NaiveTime::from_hms_opt(hour, minute, 0)?),
        });
    }
    if get(0) == "at" {
        return time(&w[1..]).map(|(n, t)| (n + 1, t));
    }
    if let Some(found) =
        english(get(0), "").map(|t| (1, t)).or_else(|| english(get(0), get(1)).map(|t| (2, t)))
    {
        return Some(found);
    }
    // Bare numbers must look like a clock: `14:30`, `9:05`, or `14.30` with two digits each.
    let bare = get(0);
    let shaped = bare.contains(':') || (bare.len() == 5 && bare.contains('.'));
    let (hour, minute) = clock(bare).filter(|_| shaped)?;
    Some((1, NaiveTime::from_hms_opt(hour, minute, 0)?))
}

/// `14`, `14.30` or `14:30`.
fn clock(word: &str) -> Option<(u32, u32)> {
    let (hour, minute) = word.split_once([':', '.']).unwrap_or((word, "00"));
    let valid = (1..=2).contains(&hour.len()) && minute.len() == 2;
    let (hour, minute) = (hour.parse().ok()?, minute.parse().ok()?);
    (valid && hour < 24 && minute < 60).then_some((hour, minute))
}

fn part_of_day(hour: u32, minute: u32, part: &str) -> Option<NaiveTime> {
    let hour = match (part, hour) {
        ("pagi", 1..=11) | ("siang", 10..=12) => hour,
        ("siang" | "sore", 1..=6) | ("malam", 6..=11) => hour + 12,
        // As a deadline, midnight belongs to the evening before it.
        ("malam", 12) => return NaiveTime::from_hms_opt(23, 59, 0),
        _ => return None,
    };
    NaiveTime::from_hms_opt(hour, minute, 0)
}

/// `2pm`, `2:30pm`, `2 pm`.
fn english(word: &str, next: &str) -> Option<NaiveTime> {
    let (digits, half) = if next.is_empty() {
        let at = word.len().checked_sub(2).filter(|at| word.is_char_boundary(*at))?;
        word.split_at(at)
    } else {
        (word, next)
    };
    let (hour, minute) = clock(digits).filter(|(hour, _)| (1..=12).contains(hour))?;
    let hour = match half {
        "am" => hour % 12,
        "pm" => hour % 12 + 12,
        _ => return None,
    };
    NaiveTime::from_hms_opt(hour, minute, 0)
}

// ---- repetition ----------------------------------------------------------------------

fn recurrence(w: &[&str]) -> Option<(usize, Rule)> {
    let get = |i: usize| w.get(i).copied().unwrap_or("");
    if !["tiap", "setiap", "every"].contains(&get(0)) {
        return None;
    }
    match (get(1), get(2)) {
        ("hari", "kerja") => return Some((3, Rule::on_days(WORKDAYS.to_vec()))),
        ("weekday" | "weekdays", _) => return Some((2, Rule::on_days(WORKDAYS.to_vec()))),
        ("tanggal" | "tgl", day) => {
            let day: u32 = day.parse().ok().filter(|d| (1..=31).contains(d))?;
            return Some((3, Rule::on_month_day(day)));
        }
        _ => {}
    }
    // "tiap minggu" is every week; "tiap hari minggu" and "tiap minggu dan rabu" name the day.
    let from = if get(1) == "hari" && weekday(get(2)).is_some() { 2 } else { 1 };
    let (count, days) = weekdays(&w[from..]);
    if count > 0 && !(from == 1 && count == 1 && get(1) == "minggu") {
        return Some((from + count, Rule::on_days(days)));
    }
    let interval = number(get(1));
    let unit = if interval.is_some() { get(2) } else { get(1) };
    let freq = match unit {
        "hari" | "day" | "days" => Freq::Daily,
        "minggu" | "week" | "weeks" => Freq::Weekly,
        "bulan" | "month" | "months" => Freq::Monthly,
        "tahun" | "year" | "years" => Freq::Yearly,
        _ => return None,
    };
    let mut rule = Rule::every(interval.unwrap_or(1), freq);
    let mut count = 2 + usize::from(interval.is_some());
    // "tiap 2 minggu senin dan jumat", "tiap 3 bulan tanggal 5"
    if interval.is_some() {
        let rest = w.get(count..).unwrap_or_default();
        match (freq, weekdays(rest), rest) {
            (Freq::Weekly, (n, days), _) if n > 0 => {
                rule.days = Rule::on_days(days).days;
                count += n;
            }
            (Freq::Monthly, _, ["tanggal" | "tgl", day, ..]) => {
                rule.month_day = Some(day.parse().ok().filter(|d| (1..=31).contains(d))?);
                count += 2;
            }
            _ => {}
        }
    }
    Some((count, rule))
}

/// `senin`, `senin dan kamis`, `mon, wed and fri`, and how many words they took.
fn weekdays(w: &[&str]) -> (usize, Vec<Weekday>) {
    let mut days = Vec::new();
    let mut count = 0;
    let mut i = 0;
    while let Some(word) = w.get(i) {
        if let Some(day) = weekday(word) {
            days.push(day);
            count = i + 1;
        } else if !(count == i && i > 0 && ["dan", "and", "&"].contains(word)) {
            break;
        }
        i += 1;
    }
    (count, days)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> Context {
        let project = |name: &str| (format!("id:{name}"), name.to_owned());
        Context {
            projects: [
                "Akademik",
                "NANOSENSE",
                "Sensor Suhu Fiktif",
                "Sensor",
                "Pelatihan Warga",
                "Riset 2026",
            ]
            .map(project)
            .to_vec(),
            tags: ["meeting", "reporting", "bkd/penunjang", "revision", "tugas akhir"]
                .map(String::from)
                .to_vec(),
            priorities: ["Tinggi", "Sedang", "Rendah"].map(String::from).to_vec(),
        }
    }

    /// `title | date time | #project @tag !priority | RRULE`, empty parts left out.
    fn show(p: &Parsed) -> String {
        let when = [p.date.map(|d| d.to_string()), p.time.map(|t| t.format("%H:%M").to_string())];
        let when = when.into_iter().flatten().collect::<Vec<_>>().join(" ");
        let mut rest: Vec<String> = Vec::new();
        rest.extend(p.project.as_ref().map(|id| id.replace("id:", "#")));
        rest.extend(p.tags.iter().map(|t| format!("@{t}")));
        rest.extend(p.priority.as_ref().map(|n| format!("!{n}")));
        let parts = [
            p.title.clone(),
            when,
            rest.join(" "),
            p.recurrence.as_ref().map(Rule::to_string).unwrap_or_default(),
        ];
        parts.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" | ")
    }

    fn check(now: &str, cases: &[(&str, &str)]) {
        let now = NaiveDateTime::parse_from_str(now, "%Y-%m-%d %H:%M").unwrap();
        let wrong: Vec<String> = cases
            .iter()
            .filter_map(|(input, expected)| {
                let got = show(&parse(input, &[], now, &context()));
                (got != *expected).then(|| format!("{input:?}\n  want {expected}\n  got  {got}"))
            })
            .collect();
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn on_an_ordinary_tuesday() {
        check(
            "2026-12-22 10:00",
            &[
                // The example from the specification.
                (
                    "Kirim nilai UTS besok jam 14 #akademik p1",
                    "Kirim nilai UTS | 2026-12-23 14:00 | #Akademik !Tinggi",
                ),
                // Relative dates
                ("a hari ini", "a | 2026-12-22"),
                ("a today", "a | 2026-12-22"),
                ("a besok", "a | 2026-12-23"),
                ("a tomorrow", "a | 2026-12-23"),
                ("a lusa", "a | 2026-12-24"),
                ("a 3 hari lagi", "a | 2026-12-25"),
                ("a tiga hari lagi", "a | 2026-12-25"),
                ("a 2 minggu lagi", "a | 2027-01-05"),
                ("a seminggu lagi", "a | 2026-12-29"),
                ("a 1 bulan lagi", "a | 2027-01-22"),
                ("a in 10 days", "a | 2027-01-01"),
                ("a minggu depan", "a | 2026-12-29"),
                ("a next week", "a | 2026-12-29"),
                ("a bulan depan", "a | 2027-01-22"),
                ("Besok kirim surat", "kirim surat | 2026-12-23"),
                ("BESOK rapat", "rapat | 2026-12-23"),
                ("rapat besok, bawa laptop", "rapat bawa laptop | 2026-12-23"),
                // Weekdays
                ("a jumat", "a | 2026-12-25"),
                ("a jum'at", "a | 2026-12-25"),
                ("a hari jumat", "a | 2026-12-25"),
                ("a senin", "a | 2026-12-28"),
                ("a selasa", "a | 2026-12-29"),
                ("a minggu", "a | 2026-12-27"),
                ("a senin depan", "a | 2026-12-28"),
                ("a jumat depan", "a | 2027-01-01"),
                ("a jumat ini", "a | 2026-12-25"),
                ("a next fri", "a | 2027-01-01"),
                ("a on friday", "a | 2026-12-25"),
                ("a pada kamis", "a | 2026-12-24"),
                // Calendar dates
                ("a 25 des", "a | 2026-12-25"),
                ("a 22 des", "a | 2026-12-22"),
                ("a 21 des", "a | 2027-12-21"),
                ("a 1 januari", "a | 2027-01-01"),
                ("a 17 agustus 2027", "a | 2027-08-17"),
                ("a dec 25", "a | 2026-12-25"),
                ("a 29 feb", "a | 2028-02-29"),
                ("a 25/12", "a | 2026-12-25"),
                ("a 3/1/2028", "a | 2028-01-03"),
                ("a 2027-02-03", "a | 2027-02-03"),
                ("a tanggal 5", "a | 2027-01-05"),
                ("a tgl 31", "a | 2026-12-31"),
                // Times
                ("a jam 14", "a | 2026-12-22 14:00"),
                ("a jam 9", "a | 2026-12-23 09:00"),
                ("a jam 14.30", "a | 2026-12-22 14:30"),
                ("a 14.30", "a | 2026-12-22 14:30"),
                ("a 14:30", "a | 2026-12-22 14:30"),
                ("a pukul 9:05 besok", "a | 2026-12-23 09:05"),
                ("a 2pm", "a | 2026-12-22 14:00"),
                ("a at 2:30 pm", "a | 2026-12-22 14:30"),
                ("a 12am besok", "a | 2026-12-23 00:00"),
                ("a 12pm", "a | 2026-12-22 12:00"),
                ("a jam 2 siang", "a | 2026-12-22 14:00"),
                ("a jam 4 sore", "a | 2026-12-22 16:00"),
                ("a jam 7 malam", "a | 2026-12-22 19:00"),
                ("a jam 7 pagi", "a | 2026-12-23 07:00"),
                ("a besok jam 12 malam", "a | 2026-12-23 23:59"),
                // Projects, tags, priorities
                ("a #nano", "a | #NANOSENSE"),
                ("a #sensor", "a | #Sensor"),
                ("a #Sensor Suhu Fiktif besok", "a | 2026-12-23 | #Sensor Suhu Fiktif"),
                ("a #suhu", "a | #Sensor Suhu Fiktif"),
                ("a #pltwrg", "a | #Pelatihan Warga"),
                ("a #riset2026", "a | #Riset 2026"),
                ("a #tidakada", "a #tidakada"),
                ("a @meeting @rev", "a | @meeting @revision"),
                ("a @bkd", "a | @bkd/penunjang"),
                ("a @asing", "a @asing"),
                ("a @tugas akhir besok", "a | 2026-12-23 | @tugas akhir"),
                ("a @Tugas Akhir, @meeting", "a | @tugas akhir @meeting"),
                // Nothing glued to a name may get lost.
                ("a #sensor-2", "a #sensor-2"),
                ("a #Sensor Suhu Fiktif: b", "a b | #Sensor Suhu Fiktif"),
                ("a p2", "a | !Sedang"),
                ("a P3", "a | !Rendah"),
                // Repetition; the first date may be today
                ("a tiap senin", "a | 2026-12-28 | FREQ=WEEKLY;BYDAY=MO"),
                ("a tiap selasa", "a | 2026-12-22 | FREQ=WEEKLY;BYDAY=TU"),
                ("a tiap selasa jam 9", "a | 2026-12-29 09:00 | FREQ=WEEKLY;BYDAY=TU"),
                ("a setiap 2 minggu", "a | 2026-12-22 | FREQ=WEEKLY;INTERVAL=2"),
                ("a setiap 2 minggu mulai jumat", "a | 2026-12-25 | FREQ=WEEKLY;INTERVAL=2"),
                ("a tiap tanggal 5", "a | 2027-01-05 | FREQ=MONTHLY;BYMONTHDAY=5"),
                ("a tiap tanggal 31", "a | 2026-12-31 | FREQ=MONTHLY;BYMONTHDAY=31"),
                ("a every weekday", "a | 2026-12-22 | FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR"),
                ("a tiap hari kerja jam 8", "a | 2026-12-23 08:00 | FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR"),
                ("a tiap hari", "a | 2026-12-22 | FREQ=DAILY"),
                ("a every 3 days", "a | 2026-12-22 | FREQ=DAILY;INTERVAL=3"),
                ("a tiap minggu", "a | 2026-12-22 | FREQ=WEEKLY"),
                ("a tiap hari minggu", "a | 2026-12-27 | FREQ=WEEKLY;BYDAY=SU"),
                ("a tiap kamis dan senin", "a | 2026-12-24 | FREQ=WEEKLY;BYDAY=MO,TH"),
                ("a every mon, wed and fri", "a | 2026-12-23 | FREQ=WEEKLY;BYDAY=MO,WE,FR"),
                ("a setiap 2 minggu senin", "a | 2026-12-28 | FREQ=WEEKLY;INTERVAL=2;BYDAY=MO"),
                (
                    "a tiap 3 bulan tanggal 5 jam 9",
                    "a | 2027-01-05 09:00 | FREQ=MONTHLY;INTERVAL=3;BYMONTHDAY=5",
                ),
                ("a tiap bulan", "a | 2026-12-22 | FREQ=MONTHLY"),
                ("a every year", "a | 2026-12-22 | FREQ=YEARLY"),
                // The last of a kind counts
                ("laporan senin besok", "laporan senin | 2026-12-23"),
                ("a p1 p3", "a p1 | !Rendah"),
            ],
        );
    }

    #[test]
    fn ordinary_words_stay_in_the_title() {
        let untouched = [
            "Beli 2.5 kg beras",
            "Baca bab 3",
            "Rekap minggu ini",
            "Laporan 2 minggu",
            "Materi minggu ke-3",
            "Surat untuk jumatan",
            "Hubungi a@meeting.id",
            "Harga 100.000",
            "Skor 45.99",
            "Ganti jam dinding",
            "Setiap orang hadir",
            "Mar dan Jun rapat",
            "31/2 bukan tanggal",
            "30 februari",
            "Ruang p12",
            "C# dasar",
            "tanggal 32",
            "Rapat 25:00",
            "naïve 😀 teks",
            "",
        ];
        check("2026-12-22 10:00", &untouched.map(|t| (t, t)));
    }

    #[test]
    fn around_month_year_and_leap_day_boundaries() {
        check(
            "2026-12-31 23:30",
            &[
                ("a besok", "a | 2027-01-01"),
                ("a lusa", "a | 2027-01-02"),
                ("a jam 8", "a | 2027-01-01 08:00"),
                ("a 23.45", "a | 2026-12-31 23:45"),
                ("a 1 jan", "a | 2027-01-01"),
                ("a 31 des", "a | 2026-12-31"),
                ("a tanggal 1", "a | 2027-01-01"),
                ("a bulan depan", "a | 2027-01-31"),
                ("a 2 bulan lagi", "a | 2027-02-28"),
                ("a tiap tanggal 30", "a | 2027-01-30 | FREQ=MONTHLY;BYMONTHDAY=30"),
            ],
        );
        check(
            "2028-02-28 09:00",
            &[
                ("a besok", "a | 2028-02-29"),
                ("a lusa", "a | 2028-03-01"),
                ("a 29 feb", "a | 2028-02-29"),
                ("a 28 feb", "a | 2028-02-28"),
                ("a tanggal 30", "a | 2028-03-30"),
                ("a senin", "a | 2028-03-06"),
                ("a senin depan", "a | 2028-03-06"),
            ],
        );
        check("2027-01-31 09:00", &[("a bulan depan", "a | 2027-02-28"), ("a tgl 31", "a | 2027-01-31")]);
        check("2026-12-27 09:00", &[("a minggu", "a | 2027-01-03"), ("a senin depan", "a | 2026-12-28")]);
    }

    #[test]
    fn a_project_without_a_visible_name_is_ignored() {
        let now = NaiveDateTime::parse_from_str("2026-12-22 10:00", "%Y-%m-%d %H:%M").unwrap();
        let context = Context { projects: vec![("id".into(), " ".into())], ..Context::default() };
        assert_eq!(show(&parse("#  a", &[], now, &context)), "# a");
        assert_eq!(show(&parse("a #  b", &[], now, &context)), "a # b");
    }

    #[test]
    fn cancelled_phrases_return_to_the_title() {
        let now = NaiveDateTime::parse_from_str("2026-12-22 10:00", "%Y-%m-%d %H:%M").unwrap();
        let with = |input: &str, ignored: &[&str]| {
            let ignored: Vec<String> = ignored.iter().map(|s| s.to_string()).collect();
            show(&parse(input, &ignored, now, &context()))
        };
        assert_eq!(with("Tonton Besok besok", &["Besok"]), "Tonton Besok | 2026-12-23");
        assert_eq!(with("rapat senin depan jam 9", &["senin depan"]), "rapat senin depan | 2026-12-23 09:00");
        assert_eq!(with("a tiap senin", &["tiap senin"]), "a tiap senin");
        assert_eq!(with("a p1 besok", &["p1", "besok"]), "a p1 besok");
    }

    #[test]
    fn token_offsets_are_utf16() {
        let now = NaiveDateTime::parse_from_str("2026-12-22 10:00", "%Y-%m-%d %H:%M").unwrap();
        let parsed = parse("😀 é besok jam 14", &[], now, &context());
        let spans: Vec<_> = parsed.tokens.iter().map(|t| (t.kind, t.start, t.end)).collect();
        assert_eq!(spans, [(Kind::Date, 5, 10), (Kind::Time, 11, 17)]);
    }

    #[test]
    fn suggestions_complete_the_word_at_the_caret() {
        let names = |input: &str, caret: usize| {
            suggest(input, caret, &context()).map(|s| (s.start, s.end, s.names.join(" ")))
        };
        assert_eq!(names("😀 a #sens", 10), Some((5, 10, "#Sensor #Sensor Suhu Fiktif #NANOSENSE".into())));
        assert_eq!(names("a @re besok", 4), Some((2, 5, "@revision @reporting".into())));
        assert_eq!(names("a #", 3).unwrap().2.split(" #").count(), 6);
        assert_eq!(names("a #akademik", 11), None);
        assert_eq!(names("a #zzz", 6), None);
        assert_eq!(names("a #sens besok", 13), None);
        assert_eq!(names("", 0), None);
        assert_eq!(names("é", 9), None);
    }

    #[test]
    fn described_rules_read_back_the_same() {
        for rule in [
            "FREQ=DAILY",
            "FREQ=DAILY;INTERVAL=3",
            "FREQ=WEEKLY",
            "FREQ=WEEKLY;BYDAY=SU",
            "FREQ=WEEKLY;BYDAY=MO,WE,SU",
            "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR",
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,FR",
            "FREQ=MONTHLY;BYMONTHDAY=31",
            "FREQ=MONTHLY;INTERVAL=3;BYMONTHDAY=5",
            "FREQ=YEARLY",
        ] {
            let words = rule.parse::<Rule>().unwrap().describe();
            assert_eq!(repetition(&words).map(|r| r.to_string()).as_deref(), Some(rule), "{words}");
        }
        assert_eq!(repetition("FREQ=DAILY"), Some(Rule::every(1, Freq::Daily)));
        for bad in ["", "senin", "tiap", "tiap senin rapat", "besok tiap senin"] {
            assert_eq!(repetition(bad), None, "{bad}");
        }
    }
}
