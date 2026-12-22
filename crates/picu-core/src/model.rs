use std::collections::BTreeMap;

use chrono::{DateTime, Local, NaiveDate, NaiveTime, SecondsFormat, Utc};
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

    pub fn complete(&mut self) {
        self.status = Some("Done".into());
        self.done = true;
    }

    pub fn reopen(&mut self) {
        self.done = false;
        self.status = None;
        self.set_due(self.due.clone());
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

    /// Date and optional time in the system time zone.
    pub fn local(&self) -> Option<(NaiveDate, Option<NaiveTime>)> {
        if let Ok(date) = self.start.parse::<NaiveDate>() {
            return Some((date, None));
        }
        let at = DateTime::parse_from_rfc3339(&self.start).ok()?.with_timezone(&Local);
        Some((at.date_naive(), Some(at.time())))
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
}

impl Default for Schema {
    /// Used only until the first sync has read the real schema.
    fn default() -> Self {
        Schema {
            properties: BTreeMap::new(),
            complete: ["Done", "Delegate", "Decluter"].map(String::from).to_vec(),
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
