//! What the calendar should show, and how that differs from what it shows. EventKit itself lives in the shell.
//!
//! Nothing is remembered between rounds. An event names its task in its notes (`picu-id`), so the calendar
//! can be compared directly, and a round that was cut short is simply finished by the next one.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::Path;

use chrono::{DateTime, Days, Local, NaiveDate, TimeDelta, Utc};

use crate::model::{Due, Task};
use crate::store::{Store, StoreError};

/// The user's choice for finished tasks.
const DONE: &str = "☁️ ";
const MARKER: &str = "picu-id: ";
/// New events are only made in this range around today. The shell reads a little more on both sides, so an
/// event made here is always found again.
const PAST: Days = Days::new(365);
const FUTURE: Days = Days::new(730);

#[derive(Debug, thiserror::Error)]
pub enum CalendarError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("Picu lain sudah menulis ke Calendar")]
    AlreadyRunning,
    #[error("Berkas kunci Calendar tidak bisa dibuka: {0}")]
    Lock(std::io::Error),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Span {
    /// Whole days, the last one included.
    Days(NaiveDate, NaiveDate),
    Time(DateTime<Utc>, DateTime<Utc>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub title: String,
    pub span: Span,
    pub notes: String,
}

#[derive(Debug, PartialEq)]
pub enum Change {
    Create(Event),
    /// Index into the events that were passed in.
    Update(usize, Event),
    Delete(usize),
}

pub struct Calendar {
    store: Store,
    /// Held for as long as the calendar is written to: two writers could give one task two events.
    _lock: File,
}

impl Calendar {
    pub fn open(path: &Path) -> Result<Self, CalendarError> {
        let lock = File::create(path.with_extension("calendar.lock")).map_err(CalendarError::Lock)?;
        lock.try_lock().map_err(|e| match e {
            std::fs::TryLockError::WouldBlock => CalendarError::AlreadyRunning,
            std::fs::TryLockError::Error(e) => CalendarError::Lock(e),
        })?;
        Ok(Calendar { store: Store::open(path)?, _lock: lock })
    }

    /// The changes that make `events`, everything found in the calendar, match the tasks.
    pub fn plan(&self, events: &[Event], today: NaiveDate) -> Result<Vec<Change>, CalendarError> {
        Ok(plan(&self.store.visible(&self.store.schema()?)?, events, today))
    }
}

fn plan(tasks: &[Task], events: &[Event], today: NaiveDate) -> Vec<Change> {
    let by_id: HashMap<&str, &Task> = tasks.iter().map(|task| (task.id.as_str(), task)).collect();
    let in_range = |event: &Event| {
        let start = match event.span {
            Span::Days(start, _) => start,
            Span::Time(start, _) => start.with_timezone(&Local).date_naive(),
        };
        start >= today - PAST && start <= today + FUTURE
    };
    let mut changes = Vec::new();
    let mut seen = HashSet::new();
    for (index, event) in events.iter().enumerate() {
        // Whatever the user put here themselves is not ours to touch.
        let Some(id) = task_id(&event.notes) else { continue };
        let task = by_id.get(id).copied().filter(|_| seen.insert(id));
        match task.and_then(|task| Some((wanted(task)?, task.url.as_deref()))) {
            Some((new, url)) if same(event, &new, url) => {}
            Some((new, _)) if in_range(&new) => changes.push(Change::Update(index, new)),
            // Out of range it would not be found again, and later be made twice.
            _ => changes.push(Change::Delete(index)),
        }
    }
    // A task that was finished before it had an event gets none, or years of history would appear.
    let new = tasks.iter().filter(|task| !task.complete && !seen.contains(task.id.as_str()));
    changes.extend(new.filter_map(wanted).filter(in_range).map(Change::Create));
    changes
}

/// `None` for a task without a date.
fn wanted(task: &Task) -> Option<Event> {
    let span = span(task.fields.due.as_ref()?)?;
    let title = match task.fields.title.trim() {
        "" => "Tanpa judul",
        title => title,
    };
    let done = if task.complete { DONE } else { "" };
    let link = task.url.as_ref().map(|url| format!("{url}\n")).unwrap_or_default();
    Some(Event { title: format!("{done}{title}"), span, notes: format!("{link}{MARKER}{}", task.id) })
}

fn span(due: &Due) -> Option<Span> {
    if let Ok(start) = due.start.parse::<NaiveDate>() {
        let end = due.end.as_deref().and_then(|end| end.parse::<NaiveDate>().ok());
        return Some(Span::Days(start, end.unwrap_or(start).max(start)));
    }
    let at = |time: &str| DateTime::parse_from_rfc3339(time).ok().map(|at| at.to_utc());
    let start = at(&due.start)?;
    let end = due.end.as_deref().and_then(at).filter(|end| *end > start);
    Some(Span::Time(start, end.unwrap_or(start + TimeDelta::minutes(30))))
}

/// Notes are only searched for the link: Google may reformat them, and comparing them would never settle.
fn same(old: &Event, new: &Event, url: Option<&str>) -> bool {
    (&old.title, &old.span) == (&new.title, &new.span) && url.is_none_or(|url| old.notes.contains(url))
}

fn task_id(notes: &str) -> Option<&str> {
    let (_, rest) = notes.split_once(MARKER)?;
    let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '-').unwrap_or(rest.len());
    Some(&rest[..end]).filter(|id| !id.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Fields;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    fn today() -> NaiveDate {
        day("2026-12-27")
    }

    fn task(id: &str, start: &str, end: Option<&str>) -> Task {
        let mut fields = Fields::new("Rapat");
        fields.set_due((!start.is_empty()).then(|| Due::new(start, end)));
        let url = Some(format!("https://notion.example/{id}"));
        let (page_id, client_id, completed_at) = (None, None, None);
        Task { id: id.into(), page_id, client_id, url, fields, complete: false, completed_at, created_at: 0 }
    }

    /// The calendar after `changes`.
    fn apply(mut events: Vec<Event>, changes: Vec<Change>) -> Vec<Event> {
        let mut gone = HashSet::new();
        for change in changes {
            match change {
                Change::Create(event) => events.push(event),
                Change::Update(index, event) => events[index] = event,
                Change::Delete(index) => drop(gone.insert(index)),
            }
        }
        let mut index = 0..;
        events.retain(|_| !gone.contains(&index.next().unwrap()));
        events
    }

    /// Runs a round and checks that a second one has nothing left to do.
    fn round(tasks: &[Task], events: Vec<Event>) -> Vec<Event> {
        let changes = plan(tasks, &events, today());
        let events = apply(events, changes);
        assert_eq!(plan(tasks, &events, today()), []);
        events
    }

    #[test]
    fn dates_become_whole_days_and_times_become_blocks() {
        let time = |text: &str| DateTime::parse_from_rfc3339(text).unwrap().to_utc();
        let nine = time("2026-12-28T09:00:00+07:00");
        for (start, end, expected) in [
            ("2026-12-28", None, Span::Days(day("2026-12-28"), day("2026-12-28"))),
            ("2026-12-29", Some("2026-12-31"), Span::Days(day("2026-12-29"), day("2026-12-31"))),
            ("2026-12-29", Some("2026-12-01"), Span::Days(day("2026-12-29"), day("2026-12-29"))),
            ("2026-12-28T09:00:00+07:00", None, Span::Time(nine, time("2026-12-28T09:30:00+07:00"))),
            (
                "2026-12-28T09:00:00+07:00",
                Some("2026-12-28T11:15:00+07:00"),
                Span::Time(nine, time("2026-12-28T11:15:00+07:00")),
            ),
            (
                "2026-12-28T09:00:00+07:00",
                Some("2026-12-28T09:00:00+07:00"),
                Span::Time(nine, time("2026-12-28T09:30:00+07:00")),
            ),
        ] {
            let events = round(&[task("a", start, end)], vec![]);
            assert_eq!(events.len(), 1, "{start}");
            assert_eq!(events[0].span, expected, "{start}");
            assert_eq!(events[0].notes, "https://notion.example/a\npicu-id: a");
        }
    }

    #[test]
    fn a_finished_task_gets_a_cloud_and_loses_it_when_reopened() {
        let mut tasks = [task("a", "2026-12-20", None)];
        let events = round(&tasks, vec![]);
        assert_eq!(events[0].title, "Rapat");
        tasks[0].complete = true;
        let events = round(&tasks, events);
        assert_eq!((events.len(), events[0].title.as_str()), (1, "☁️ Rapat"));
        tasks[0].complete = false;
        assert_eq!(round(&tasks, events)[0].title, "Rapat");
    }

    #[test]
    fn no_events_for_undated_finished_or_distant_tasks() {
        let mut done = task("done", "2026-12-28", None);
        done.complete = true;
        let tasks = [
            task("undated", "", None),
            done,
            task("too-old", "2025-12-26", None),
            task("oldest", "2025-12-27", None),
            task("latest", "2028-12-26", None),
            task("too-late", "2028-12-27", None),
        ];
        let events = round(&tasks, vec![]);
        let ids: Vec<_> = events.iter().filter_map(|event| task_id(&event.notes)).collect();
        assert_eq!(ids, ["oldest", "latest"]);
    }

    #[test]
    fn events_go_with_their_date_or_task_and_foreign_ones_stay() {
        let events = round(&[task("a", "2026-12-28", None), task("b", "2026-12-28", None)], vec![]);
        let mut own = events[0].clone();
        own.notes = "catatan sendiri".into();
        let events = round(&[task("a", "", None)], [events, vec![own.clone()]].concat());
        assert_eq!(events, [own]);
    }

    #[test]
    fn repairs_duplicates_and_changes_made_in_the_calendar() {
        let tasks = [task("a", "2026-12-28", None)];
        let good = round(&tasks, vec![]).remove(0);
        let mut moved = good.clone();
        moved.span = Span::Days(day("2027-01-05"), day("2027-01-05"));
        assert_eq!(round(&tasks, vec![moved, good.clone()]), std::slice::from_ref(&good));
        let mut renamed = good.clone();
        renamed.title = "Lain".into();
        assert_eq!(round(&tasks, vec![renamed]), [good]);
    }

    #[test]
    fn a_task_moved_out_of_range_takes_its_event_along() {
        let events = round(&[task("a", "2026-12-28", None)], vec![]);
        assert_eq!(events.len(), 1);
        assert_eq!(round(&[task("a", "2030-01-01", None)], events), []);
    }

    #[test]
    fn reformatted_notes_are_left_alone_and_a_new_link_is_added() {
        let mut tasks = [task("a-1", "2026-12-28", None)];
        let url = tasks[0].url.take().unwrap();
        let events = round(&tasks, vec![]);
        assert_eq!(events[0].notes, "picu-id: a-1");
        tasks[0].url = Some(url.clone());
        let mut events = round(&tasks, events);
        events[0].notes = format!("<p><a href=\"{url}\">{url}</a><br>picu-id: a-1</p>");
        assert_eq!(plan(&tasks, &events, today()), []);
    }

    #[test]
    fn hidden_tasks_lose_their_event_and_there_is_one_writer() {
        let path = std::env::temp_dir().join(format!("picu-calendar-{}.db", uuid::Uuid::new_v4()));
        let mut store = Store::open(&path).unwrap();
        let mut fields = Fields::new("Rapat");
        fields.set_due(Some(Due::on(today())));
        store.create(fields).unwrap();
        let calendar = Calendar::open(&path).unwrap();
        assert!(matches!(Calendar::open(&path), Err(CalendarError::AlreadyRunning)));
        let events = apply(vec![], calendar.plan(&[], today()).unwrap());
        assert_eq!(events.len(), 1);
        store.conn.execute("UPDATE tasks SET hidden = 'trashed'", []).unwrap();
        assert_eq!(calendar.plan(&events, today()).unwrap(), [Change::Delete(0)]);
        for file in [path.with_extension("calendar.lock"), path] {
            std::fs::remove_file(file).unwrap();
        }
    }
}
