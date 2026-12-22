//! Repetition rules, stored as RRULE text in the `Recurrence` property.
//!
//! Covers what the parser can produce plus `UNTIL`. Anything else is refused rather than guessed.
//! One deliberate difference from RFC 5545: a day the month does not have means its last day,
//! so "every 31st" still happens in February.

use std::fmt;
use std::str::FromStr;

use chrono::{Datelike, Days, Months, NaiveDate, Weekday};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub freq: Freq,
    pub interval: u32,
    /// Weekly rules only, in calendar order. Empty means the weekday of the due date.
    pub days: Vec<Weekday>,
    /// Monthly rules only. `None` means the day of the due date.
    pub month_day: Option<u32>,
    /// The last possible date.
    pub until: Option<NaiveDate>,
}

const FREQS: [(Freq, &str, &str); 4] = [
    (Freq::Daily, "DAILY", "hari"),
    (Freq::Weekly, "WEEKLY", "minggu"),
    (Freq::Monthly, "MONTHLY", "bulan"),
    (Freq::Yearly, "YEARLY", "tahun"),
];
const DAYS: [(Weekday, &str, &str); 7] = [
    (Weekday::Mon, "MO", "senin"),
    (Weekday::Tue, "TU", "selasa"),
    (Weekday::Wed, "WE", "rabu"),
    (Weekday::Thu, "TH", "kamis"),
    (Weekday::Fri, "FR", "jumat"),
    (Weekday::Sat, "SA", "sabtu"),
    (Weekday::Sun, "SU", "minggu"),
];
pub const WORKDAYS: [Weekday; 5] = [Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri];

impl Rule {
    pub fn every(interval: u32, freq: Freq) -> Self {
        Rule { freq, interval, days: Vec::new(), month_day: None, until: None }
    }

    pub fn on_days(mut days: Vec<Weekday>) -> Self {
        days.sort_by_key(|d| d.num_days_from_monday());
        days.dedup();
        Rule { days, ..Rule::every(1, Freq::Weekly) }
    }

    pub fn on_month_day(day: u32) -> Self {
        Rule { month_day: Some(day), ..Rule::every(1, Freq::Monthly) }
    }

    /// Where a new series starts: the first matching date, `from` included.
    pub fn first(&self, from: NaiveDate) -> NaiveDate {
        from.iter_days().take(62).find(|date| self.matches(*date)).unwrap_or(from)
    }

    fn matches(&self, date: NaiveDate) -> bool {
        (self.days.is_empty() || self.days.contains(&date.weekday()))
            && self.month_day.is_none_or(|day| clamp(date, day) == date)
    }

    /// The first date after `after` in the series that contains `anchor`.
    pub fn next(&self, anchor: NaiveDate, after: NaiveDate) -> Option<NaiveDate> {
        let step = u64::from(self.interval);
        let months = |n: u64| anchor.checked_add_months(Months::new(u32::try_from(n).ok()?));
        let date =
            match self.freq {
                Freq::Daily => {
                    (0..).map_while(|n| anchor.checked_add_days(Days::new(n * step))).find(|d| *d > after)
                }
                Freq::Weekly if self.days.is_empty() => {
                    (0..).map_while(|n| anchor.checked_add_days(Days::new(n * step * 7))).find(|d| *d > after)
                }
                Freq::Weekly => {
                    let monday = |d: NaiveDate| d - Days::new(d.weekday().num_days_from_monday().into());
                    let weeks = |d: NaiveDate| (monday(d) - monday(anchor)).num_weeks();
                    after.max(anchor).iter_days().skip(1).take(7 * (self.interval as usize + 1)).find(|d| {
                        self.days.contains(&d.weekday()) && weeks(*d) % i64::from(self.interval) == 0
                    })
                }
                Freq::Monthly => {
                    let day = self.month_day.unwrap_or(anchor.day());
                    (0..)
                        .map_while(|n| months(n * step))
                        .map(|d| clamp(d, day))
                        .find(|d| *d > after && *d > anchor)
                }
                // February 29 waits for the next leap year.
                Freq::Yearly => {
                    (0..).map_while(|n| months(n * step * 12)).find(|d| *d > after && d.day() == anchor.day())
                }
            }?;
        self.until.is_none_or(|until| date <= until).then_some(date)
    }

    /// The same rule with the day of the month written out where a short month would lose it.
    pub fn pinned(&self, anchor: NaiveDate) -> Self {
        let mut rule = self.clone();
        if rule.freq == Freq::Monthly && rule.month_day.is_none() && anchor.day() > 28 {
            rule.month_day = Some(anchor.day());
        }
        rule
    }

    /// In words the parser understands, unless the rule has an end.
    pub fn describe(&self) -> String {
        let (_, _, unit) = FREQS[self.freq as usize];
        let every =
            if self.interval > 1 { format!("tiap {} {unit}", self.interval) } else { format!("tiap {unit}") };
        let names: Vec<&str> =
            DAYS.iter().filter(|(d, ..)| self.days.contains(d)).map(|(.., n)| *n).collect();
        let mut text = match (names.as_slice(), self.month_day) {
            ([], None) => every,
            ([], Some(day)) if self.interval == 1 => format!("tiap tanggal {day}"),
            ([], Some(day)) => format!("{every} tanggal {day}"),
            (_, _) if self.interval > 1 => format!("{every} {}", names.join(" dan ")),
            (_, _) if self.days == WORKDAYS => "tiap hari kerja".into(),
            (["minggu"], _) => "tiap hari minggu".into(),
            _ => format!("tiap {}", names.join(" dan ")),
        };
        if let Some(until) = self.until {
            text.push_str(&format!(" sampai {until}"));
        }
        text
    }
}

/// `day` in the month of `date`, or the last day if the month is shorter.
fn clamp(date: NaiveDate, day: u32) -> NaiveDate {
    (28..=day.max(28)).rev().find_map(|d| date.with_day(d.min(day))).unwrap_or(date)
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "FREQ={}", FREQS[self.freq as usize].1)?;
        if self.interval > 1 {
            write!(f, ";INTERVAL={}", self.interval)?;
        }
        if !self.days.is_empty() {
            let codes: Vec<&str> =
                DAYS.iter().filter(|(d, ..)| self.days.contains(d)).map(|(_, code, _)| *code).collect();
            write!(f, ";BYDAY={}", codes.join(","))?;
        }
        if let Some(day) = self.month_day {
            write!(f, ";BYMONTHDAY={day}")?;
        }
        if let Some(until) = self.until {
            write!(f, ";UNTIL={}", until.format("%Y%m%d"))?;
        }
        Ok(())
    }
}

impl FromStr for Rule {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let text = text.trim().to_uppercase();
        let text = text.strip_prefix("RRULE:").unwrap_or(&text);
        let mut freq = None;
        let mut rule = Rule::every(1, Freq::Daily);
        for part in text.split(';').filter(|part| !part.is_empty()) {
            let (key, value) = part.split_once('=').ok_or(())?;
            match key {
                "FREQ" => freq = FREQS.iter().find(|(_, code, _)| *code == value).map(|(freq, ..)| *freq),
                "INTERVAL" => {
                    rule.interval = value.parse().ok().filter(|n| (1..1000).contains(n)).ok_or(())?;
                }
                "BYDAY" => {
                    let day = |code: &str| DAYS.iter().find(|(_, c, _)| *c == code).map(|(day, ..)| *day);
                    let days: Option<Vec<Weekday>> = value.split(',').map(day).collect();
                    rule.days = Rule::on_days(days.ok_or(())?).days;
                }
                "BYMONTHDAY" => {
                    rule.month_day = Some(value.parse().ok().filter(|d| (1..=31).contains(d)).ok_or(())?);
                }
                "UNTIL" => {
                    let date = value.get(..8).ok_or(())?;
                    rule.until = Some(NaiveDate::parse_from_str(date, "%Y%m%d").map_err(|_| ())?);
                }
                "WKST" if value == "MO" => {}
                _ => return Err(()),
            }
        }
        rule.freq = freq.ok_or(())?;
        if rule.freq == Freq::Daily && rule.interval == 1 && !rule.days.is_empty() {
            rule.freq = Freq::Weekly;
        }
        let fits = (rule.days.is_empty() || rule.freq == Freq::Weekly)
            && (rule.month_day.is_none() || rule.freq == Freq::Monthly);
        fits.then_some(rule).ok_or(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn next_dates() {
        // Rule, due date, completed on, next date ("" when the series is over).
        let cases = [
            ("FREQ=DAILY", "2026-12-31", "2026-12-31", "2027-01-01"),
            ("FREQ=DAILY", "2026-12-20", "2026-12-22", "2026-12-23"),
            ("FREQ=DAILY", "2026-12-25", "2026-12-22", "2026-12-26"),
            ("FREQ=DAILY;INTERVAL=3", "2026-12-20", "2026-12-22", "2026-12-23"),
            ("FREQ=DAILY;INTERVAL=3", "2026-12-20", "2026-12-23", "2026-12-26"),
            ("FREQ=WEEKLY", "2026-12-22", "2026-12-22", "2026-12-29"),
            ("FREQ=WEEKLY;INTERVAL=2", "2026-12-22", "2026-12-30", "2027-01-05"),
            ("FREQ=WEEKLY;BYDAY=MO", "2026-12-21", "2026-12-22", "2026-12-28"),
            ("FREQ=WEEKLY;BYDAY=MO,TH", "2026-12-21", "2026-12-21", "2026-12-24"),
            ("FREQ=WEEKLY;BYDAY=MO,TH", "2026-12-24", "2026-12-24", "2026-12-28"),
            ("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR", "2026-12-25", "2026-12-25", "2026-12-28"),
            // Every second week counts from the week of the due date.
            ("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,FR", "2026-12-21", "2026-12-21", "2026-12-25"),
            ("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,FR", "2026-12-25", "2026-12-25", "2027-01-04"),
            ("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,FR", "2026-12-21", "2026-12-29", "2027-01-04"),
            ("FREQ=MONTHLY", "2026-12-05", "2026-12-06", "2027-01-05"),
            ("FREQ=MONTHLY", "2027-01-31", "2027-01-31", "2027-02-28"),
            ("FREQ=MONTHLY;BYMONTHDAY=31", "2027-02-28", "2027-02-28", "2027-03-31"),
            ("FREQ=MONTHLY;BYMONTHDAY=31", "2028-01-31", "2028-01-31", "2028-02-29"),
            ("FREQ=MONTHLY;BYMONTHDAY=5", "2026-12-03", "2026-12-03", "2026-12-05"),
            ("FREQ=MONTHLY;BYMONTHDAY=5", "2026-10-05", "2026-12-22", "2027-01-05"),
            ("FREQ=MONTHLY;INTERVAL=3", "2026-11-30", "2026-11-30", "2027-02-28"),
            ("FREQ=YEARLY", "2026-12-22", "2026-12-22", "2027-12-22"),
            ("FREQ=YEARLY", "2028-02-29", "2028-02-29", "2032-02-29"),
            ("FREQ=DAILY;UNTIL=20261223T170000Z", "2026-12-22", "2026-12-22", "2026-12-23"),
            ("FREQ=DAILY;UNTIL=20261223", "2026-12-23", "2026-12-23", ""),
        ];
        for (rule, due, done, expected) in cases {
            let (due, done) = (date(due), date(done));
            let next = rule.parse::<Rule>().unwrap().next(due, due.max(done));
            let next = next.map(|d| d.to_string()).unwrap_or_default();
            assert_eq!(next, expected, "{rule} due {due} done {done}");
        }
    }

    #[test]
    fn a_month_end_survives_february() {
        let mut due = date("2026-12-31");
        let mut rule = Rule::every(1, Freq::Monthly);
        let mut seen = Vec::new();
        for _ in 0..4 {
            rule = rule.pinned(due);
            due = rule.next(due, due).unwrap();
            seen.push(due.to_string());
        }
        assert_eq!(seen, ["2027-01-31", "2027-02-28", "2027-03-31", "2027-04-30"]);
    }

    #[test]
    fn text_forms() {
        for text in
            ["FREQ=DAILY", "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,FR", "FREQ=MONTHLY;BYMONTHDAY=5;UNTIL=20270101"]
        {
            assert_eq!(text.parse::<Rule>().unwrap().to_string(), text);
        }
        let loose: Rule = " rrule:freq=daily;byday=FR,MO;wkst=MO ".parse().unwrap();
        assert_eq!(loose.to_string(), "FREQ=WEEKLY;BYDAY=MO,FR");
        for bad in [
            "",
            "besok",
            "FREQ=HOURLY",
            "INTERVAL=2",
            "FREQ=DAILY;COUNT=3",
            "FREQ=DAILY;INTERVAL=0",
            "FREQ=MONTHLY;BYDAY=1MO",
            "FREQ=MONTHLY;BYDAY=MO",
            "FREQ=WEEKLY;BYMONTHDAY=2",
            "FREQ=DAILY;UNTIL=é2345678",
        ] {
            assert!(bad.parse::<Rule>().is_err(), "{bad}");
        }
    }
}
