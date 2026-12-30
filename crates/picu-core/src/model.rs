use std::collections::BTreeMap;

use chrono::{DateTime, Local, NaiveDate, NaiveTime, SecondsFormat, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Changed fields only, keyed by the field names of [`Fields`].
pub type Patch = Map<String, Value>;

/// The synced part of a task. Every field maps to one Notion property.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fields {
    pub title: String,
    pub status: Option<String>,
    pub done: bool,
    pub due: Option<Due>,
    pub priority: Option<String>,
    pub projects: Vec<String>,
    pub tags: Vec<String>,
    pub note: String,
    pub recurrence: String,
    /// The task this one is a step of: its page ID, or its local ID until that page exists.
    pub parent: Option<String>,
}

impl Fields {
    pub fn new(title: &str) -> Self {
        Fields { title: title.trim().to_owned(), ..Default::default() }
    }

    /// Scheduling moves a task between `Not started` and `Backlog`; other statuses stay.
    pub fn set_due(&mut self, due: Option<Due>) {
        match (self.status.as_deref(), &due) {
            (Some("Not started") | None, Some(_)) => self.status = Some("Backlog".into()),
            (Some("Backlog") | None, None) => self.status = Some("Not started".into()),
            _ => {}
        }
        self.due = due;
    }

    /// Moves the task to `date`, keeping its time of day and duration unless `time` replaces them. Of a range of days
    /// only the start moves, because its end is the deadline. From the deadline on, `date` is all that is left.
    pub fn reschedule(&mut self, date: Option<NaiveDate>, time: Option<NaiveTime>) {
        let Some(date) = date else { return self.set_due(None) };
        let mut due = self.shifted(date, time);
        if let Ok(start) = due.start.parse() {
            due = Due::days(start, self.due.as_ref().and_then(Due::until));
        }
        self.set_due(Some(due));
    }

    /// The due date moved to `date` as a whole, its end included.
    fn shifted(&self, date: NaiveDate, time: Option<NaiveTime>) -> Due {
        let old = self.due.as_ref().and_then(|d| Some((d.local()?, d.end.clone())));
        let kept_time = old.as_ref().and_then(|((_, time), _)| *time);
        let start = Due::at(date, time.or(kept_time));
        let end = old.and_then(|((old_date, old_time), end)| {
            let (end_date, end_time) = Due { start: end?, end: None }.local()?;
            let span = end_date.and_time(end_time?) - old_date.and_time(old_time?);
            let (new_date, new_time) = start.local()?;
            let new_end = new_date.and_time(new_time?) + span;
            Some(Due::at(new_end.date(), Some(new_end.time())).start)
        });
        let end = end.or_else(|| {
            // An all-day range moves as a whole.
            let due = self.due.as_ref()?;
            let from: NaiveDate = due.start.parse().ok()?;
            let to: NaiveDate = due.end.as_ref()?.parse().ok()?;
            time.is_none().then(|| (date + (to - from)).to_string())
        });
        Due { end, ..start }
    }

    pub fn complete(&mut self) {
        self.status = Some("Done".into());
        self.done = true;
    }

    pub fn reopen(&mut self) {
        self.done = false;
        self.status = None;
        self.set_due(self.due.clone());
    }

    /// The next task of a repeating series: the same task, active again on `date`.
    pub fn repeated(&self, date: NaiveDate, recurrence: String) -> Self {
        let mut next = Fields { done: false, status: None, recurrence, ..self.clone() };
        next.set_due(Some(self.shifted(date, None)));
        next
    }

    /// The fields that must change to turn `self` into `other`.
    pub fn diff(&self, other: &Fields) -> Patch {
        let before = self.to_patch();
        other.to_patch().into_iter().filter(|(k, v)| before.get(k) != Some(v)).collect()
    }

    pub fn to_patch(&self) -> Patch {
        match serde_json::to_value(self) {
            Ok(Value::Object(map)) => map,
            _ => unreachable!("Fields always serializes to an object"),
        }
    }

    pub fn overlay(&self, patch: &Patch) -> Result<Fields, serde_json::Error> {
        let mut map = self.to_patch();
        map.extend(patch.clone());
        serde_json::from_value(Value::Object(map))
    }
}

/// `YYYY-MM-DD`, or an instant normalized to UTC so equal times always compare equal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Due {
    pub start: String,
    pub end: Option<String>,
}

impl Due {
    pub fn new(start: &str, end: Option<&str>) -> Self {
        Due { start: normalize(start), end: end.map(normalize) }
    }

    pub fn on(date: NaiveDate) -> Self {
        Due { start: date.to_string(), end: None }
    }

    /// Whole days. An end that is not after the start is no end.
    pub fn days(start: NaiveDate, end: Option<NaiveDate>) -> Self {
        Due { end: end.filter(|end| *end > start).map(|end| end.to_string()), ..Due::on(start) }
    }

    /// A local date, with a local time if given. A time skipped by a clock change moves on an hour.
    pub fn at(date: NaiveDate, time: Option<NaiveTime>) -> Self {
        let Some(time) = time else { return Due::on(date) };
        let local = date.and_time(time);
        let at = local
            .and_local_timezone(Local)
            .earliest()
            .or_else(|| (local + TimeDelta::hours(1)).and_local_timezone(Local).earliest());
        at.map_or_else(|| Due::on(date), |at| Due::new(&at.to_rfc3339(), None))
    }

    /// Date and optional time in the system time zone.
    pub fn local(&self) -> Option<(NaiveDate, Option<NaiveTime>)> {
        if let Ok(date) = self.start.parse::<NaiveDate>() {
            return Some((date, None));
        }
        let at = DateTime::parse_from_rfc3339(&self.start).ok()?.with_timezone(&Local);
        Some((at.date_naive(), Some(at.time())))
    }

    /// The last day in the system time zone, if that is after the first. It is the deadline then.
    pub fn until(&self) -> Option<NaiveDate> {
        let (first, _) = self.local()?;
        let (last, _) = Due { start: self.end.clone()?, end: None }.local()?;
        (last > first).then_some(last)
    }
}

fn normalize(value: &str) -> String {
    match DateTime::parse_from_rfc3339(value) {
        Ok(at) => at.with_timezone(&Utc).to_rfc3339_opts(SecondsFormat::Secs, true),
        Err(_) => value.to_owned(),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Task {
    /// Local key: the `Client ID` for tasks created here, the page ID otherwise.
    pub id: String,
    pub page_id: Option<String>,
    pub client_id: Option<String>,
    pub url: Option<String>,
    #[serde(flatten)]
    pub fields: Fields,
    pub complete: bool,
    /// Unix milliseconds.
    pub completed_at: Option<i64>,
    pub created_at: i64,
}

impl Task {
    /// Whether `parent`, as stored in [`Fields`], means this task.
    pub fn is(&self, parent: &str) -> bool {
        self.id == parent || self.page_id.as_deref() == Some(parent)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub category: Option<String>,
    pub status: Option<String>,
    pub due: Option<Due>,
}

impl Project {
    pub fn is_area(&self) -> bool {
        self.category.as_deref() == Some("SPACE")
    }
}

/// The parts of the Task Tracker schema the app depends on, read at runtime.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Schema {
    /// Property name to option names (empty for properties without options).
    pub properties: BTreeMap<String, Vec<String>>,
    /// Status options in the Complete group.
    pub complete: Vec<String>,
    /// The same for the Project Tracker.
    #[serde(default)]
    pub complete_projects: Vec<String>,
}

impl Default for Schema {
    /// Used only until the first sync has read the real schema.
    fn default() -> Self {
        Schema {
            properties: BTreeMap::new(),
            complete: ["Done", "Delegate", "Decluter"].map(String::from).to_vec(),
            complete_projects: ["Done", "Decluter"].map(String::from).to_vec(),
        }
    }
}

impl Schema {
    pub fn is_complete(&self, fields: &Fields) -> bool {
        fields.done || fields.status.as_ref().is_some_and(|s| self.complete.contains(s))
    }

    pub fn has(&self, property: &str) -> bool {
        self.properties.contains_key(property)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_follows_due_date() {
        let mut f = Fields::new("  x ");
        assert_eq!(f.title, "x");
        f.set_due(None);
        assert_eq!(f.status.as_deref(), Some("Not started"));
        f.set_due(Some(Due::new("2026-12-25", None)));
        assert_eq!(f.status.as_deref(), Some("Backlog"));
        f.complete();
        assert!(f.done);
        f.reopen();
        assert_eq!((f.done, f.status.as_deref()), (false, Some("Backlog")));
        f.set_due(None);
        assert_eq!(f.status.as_deref(), Some("Not started"));
        for keep in ["In progress", "Waiting for", "Opsi Baru"] {
            f.status = Some(keep.into());
            f.set_due(Some(Due::new("2026-12-25", None)));
            f.set_due(None);
            assert_eq!(f.status.as_deref(), Some(keep));
        }
    }

    #[test]
    fn rescheduling_keeps_time_and_duration() {
        let day = |s: &str| Some(s.parse::<NaiveDate>().unwrap());
        let time = |s: &str| Some(s.parse::<NaiveTime>().unwrap());
        let mut f = Fields::new("x");
        f.reschedule(day("2026-12-31"), None);
        assert_eq!(f.due, Some(Due::new("2026-12-31", None)));
        assert_eq!(f.status.as_deref(), Some("Backlog"));
        f.reschedule(day("2026-12-31"), time("14:00:00"));
        f.reschedule(day("2027-01-02"), None);
        assert_eq!(f.due.as_ref().unwrap().local(), Some((day("2027-01-02").unwrap(), time("14:00:00"))));

        let start = Due::at(day("2026-12-31").unwrap(), time("23:30:00")).start;
        let end = Due::at(day("2027-01-01").unwrap(), time("00:30:00")).start;
        f.due = Some(Due { start, end: Some(end) });
        f.reschedule(day("2027-02-01"), time("09:00:00"));
        let due = f.due.clone().unwrap();
        assert_eq!(due.end, Some(Due::at(day("2027-02-01").unwrap(), time("10:00:00")).start));

        f.reschedule(None, None);
        assert_eq!((f.due.clone(), f.status.as_deref()), (None, Some("Not started")));
    }

    #[test]
    fn a_range_keeps_its_deadline_when_its_start_moves() {
        let day = |s: &str| s.parse::<NaiveDate>().unwrap();
        let range = Due::new("2027-01-01", Some("2027-01-22"));
        for (date, expected) in [
            ("2027-01-03", Due::new("2027-01-03", Some("2027-01-22"))),
            ("2026-12-30", Due::new("2026-12-30", Some("2027-01-22"))),
            // From the deadline on, the new date is all that is left.
            ("2027-01-22", Due::new("2027-01-22", None)),
            ("2027-02-01", Due::new("2027-02-01", None)),
        ] {
            let mut f = Fields { due: Some(range.clone()), ..Fields::new("x") };
            f.reschedule(Some(day(date)), None);
            assert_eq!(f.due, Some(expected), "{date}");
        }
        // Whole days have no time, so a time makes it a single moment.
        let nine = "09:00:00".parse::<NaiveTime>().ok();
        let mut f = Fields { due: Some(range.clone()), ..Fields::new("x") };
        f.reschedule(Some(day("2027-01-03")), nine);
        assert_eq!(f.due, Some(Due::at(day("2027-01-03"), nine)));
        // The next one of a series moves as a whole.
        let f = Fields { due: Some(range), ..Fields::new("x") };
        let next = f.repeated(day("2027-02-01"), String::new());
        assert_eq!(next.due, Some(Due::new("2027-02-01", Some("2027-02-22"))));
        assert_eq!(next.status.as_deref(), Some("Backlog"));
    }

    #[test]
    fn only_a_later_day_makes_a_range() {
        let day = |s: &str| s.parse::<NaiveDate>().unwrap();
        let at = |date: &str, time: &str| Due::at(day(date), time.parse().ok()).start;
        let timed = |start: String, end: String| Due { start, end: Some(end) };
        for (due, expected) in [
            (Due::new("2027-01-01", None), None),
            (Due::new("2027-01-01", Some("2027-01-22")), Some(day("2027-01-22"))),
            (Due::new("2027-01-01", Some("2027-01-01")), None),
            (Due::new("2027-01-05", Some("2027-01-01")), None),
            (timed(at("2027-01-01", "09:00:00"), at("2027-01-01", "11:30:00")), None),
            (timed(at("2027-01-01", "09:00:00"), at("2027-01-03", "11:30:00")), Some(day("2027-01-03"))),
        ] {
            assert_eq!(due.until(), expected, "{due:?}");
        }
        assert_eq!(
            Due::days(day("2027-01-01"), Some(day("2027-01-02"))),
            Due::new("2027-01-01", Some("2027-01-02"))
        );
        assert_eq!(Due::days(day("2027-01-02"), Some(day("2027-01-02"))), Due::on(day("2027-01-02")));
    }

    #[test]
    fn equal_instants_compare_equal() {
        assert_eq!(Due::new("2027-01-01T14:00:00.000+07:00", None), Due::new("2027-01-01T07:00:00Z", None));
        assert_eq!(Due::new("2027-01-01", None).start, "2027-01-01");
    }

    #[test]
    fn diff_and_overlay_are_inverse() {
        let a = Fields::new("a");
        let mut b = a.clone();
        b.set_due(Some(Due::new("2026-12-25", None)));
        let patch = a.diff(&b);
        assert_eq!(patch.keys().collect::<Vec<_>>(), ["due", "status"]);
        assert_eq!(a.overlay(&patch).unwrap(), b);
    }
}
