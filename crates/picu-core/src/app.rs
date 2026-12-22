//! Everything a UI can ask for, as one serializable command set over the local store.

use chrono::{DateTime, Local, NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::model::{Due, Fields, Patch, Task};
use crate::parser::{self, Parsed};
use crate::recurrence::Rule;
use crate::store::{Store, StoreError, View};
use crate::sync::Signal;

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// Counts, projects and schema options.
    Sidebar,
    View {
        view: View,
    },
    /// What `Add` would make of the text so far, and names to complete at the caret (UTF-16).
    Parse {
        text: String,
        #[serde(default)]
        ignored: Vec<String>,
        caret: usize,
    },
    /// `text` is read by the parser. `view` supplies what a task added there should get.
    Add {
        text: String,
        /// Phrases whose interpretation the user cancelled.
        #[serde(default)]
        ignored: Vec<String>,
        view: View,
    },
    Complete {
        id: String,
    },
    Reopen {
        id: String,
    },
    Reschedule {
        ids: Vec<String>,
        date: Option<NaiveDate>,
        time: Option<String>,
    },
    Move {
        id: String,
        project: Option<String>,
    },
    Prioritize {
        id: String,
        priority: Option<String>,
    },
    /// Only the fields that are present change, so an open form cannot revert newer values from Notion.
    Update {
        id: String,
        title: Option<String>,
        note: Option<String>,
        status: Option<String>,
        tags: Option<Vec<String>>,
        due: Option<When>,
        /// `tiap senin`, or empty to stop repeating.
        repeat: Option<String>,
    },
    Undo,
    /// Refused changes and the conflict log.
    Details,
    DropFailed {
        id: String,
    },
    Retry,
    Refresh,
}

/// A complete due date: no `date` clears it, no `time` makes it all-day.
#[derive(Clone, Debug, Deserialize)]
pub struct When {
    date: Option<NaiveDate>,
    time: Option<String>,
}

impl Command {
    /// What the sync engine should hear once the command succeeded.
    pub fn signal(&self) -> Option<Signal> {
        match self {
            Command::Sidebar | Command::View { .. } | Command::Parse { .. } | Command::Details => None,
            Command::Retry => Some(Signal::Retry),
            Command::Refresh => Some(Signal::Focused),
            _ => Some(Signal::Changed),
        }
    }
}

enum Undo {
    Created(String),
    Edited(Vec<(String, Patch)>),
}

/// A task as a list row: dates are already in the system time zone.
#[derive(Serialize)]
struct Row {
    #[serde(flatten)]
    task: Task,
    date: Option<NaiveDate>,
    time: Option<String>,
    /// The repetition in words, or as written when it is not understood. Empty if there is none.
    repeats: String,
}

/// An active task that is due at a time of day.
#[derive(Clone, Debug, PartialEq)]
pub struct Reminder {
    pub id: String,
    pub title: String,
    pub at: DateTime<Local>,
}

/// What the menu bar and the notifications show.
#[derive(Debug)]
pub struct Agenda {
    /// Active tasks due today or earlier.
    pub today: u32,
    /// Still to come, soonest first.
    pub reminders: Vec<Reminder>,
}

pub struct App {
    store: Store,
    undo: Vec<(String, Undo)>,
}

impl App {
    pub fn new(store: Store) -> Self {
        App { store, undo: Vec::new() }
    }

    pub fn run(&mut self, command: Command) -> Result<Value, StoreError> {
        let today = Local::now().date_naive();
        match command {
            Command::Sidebar => {
                let schema = self.store.schema()?;
                let counts = self.store.counts(today)?;
                let projects: Vec<Value> = self
                    .store
                    .projects()?
                    .into_iter()
                    .map(|p| {
                        json!({
                            "id": p.id, "name": p.name, "area": p.is_area(),
                            "complete": p.status.is_some_and(|s| schema.complete_projects.contains(&s)),
                            "count": counts.projects.get(&p.id).unwrap_or(&0),
                        })
                    })
                    .collect();
                let options = |name: &str| schema.properties.get(name).cloned().unwrap_or_default();
                return Ok(json!({
                    "today": today, "counts": counts, "projects": projects,
                    "statuses": options("Status"), "priorities": options("Prioritas"), "tags": options("Tags"),
                }));
            }
            Command::View { view } => {
                let rows: Vec<Row> = self.store.view(&view, today)?.into_iter().map(row).collect();
                return Ok(json!(rows));
            }
            Command::Parse { text, ignored, caret } => {
                let context = self.context()?;
                let parsed = parser::parse(&text, &ignored, Local::now().naive_local(), &context);
                let project = parsed.project.as_ref().and_then(|id| self.project_name(id, &context));
                return Ok(json!({
                    "title": parsed.title, "date": parsed.date, "time": parsed.time.map(clock),
                    "project": project, "tags": parsed.tags, "priority": parsed.priority,
                    "recurrence": parsed.recurrence.map(|r| r.to_string()), "tokens": parsed.tokens,
                    "suggestions": parser::suggest(&text, caret, &context),
                }));
            }
            Command::Add { text, ignored, view } => {
                let context = self.context()?;
                let parsed = parser::parse(&text, &ignored, Local::now().naive_local(), &context);
                let fields = compose(parsed, view, today);
                let title = fields.title.clone();
                let place = fields.projects.first().and_then(|id| self.project_name(id, &context));
                let id = self.store.create(fields)?;
                self.remember(format!("Ditambahkan: {title}"), Undo::Created(id.clone()));
                return Ok(json!({ "id": id, "title": title, "place": place.unwrap_or("Inbox") }));
            }
            Command::Complete { id } => {
                self.edit("Selesai", id.clone(), Fields::complete)?;
                let next = self.store.next_of(&id)?.map(row);
                let recurrence = self.store.task(&id)?.map(|t| t.fields.recurrence).unwrap_or_default();
                let unknown = !recurrence.is_empty() && recurrence.parse::<Rule>().is_err();
                return Ok(json!({ "next": next, "unknown_rule": unknown }));
            }
            Command::Reopen { id } => self.edit("Dibuka lagi", id, Fields::reopen)?,
            Command::Reschedule { ids, date, time } => {
                let time = parse_clock(time);
                let patches = self.store.edit_all(&ids, |f| f.reschedule(date, time))?;
                let label = match ids.as_slice() {
                    [id] => format!("Dijadwalkan ulang: {}", self.title(id)?),
                    many => format!("{} task dijadwalkan ulang", many.len()),
                };
                self.remember_edits(label, ids.into_iter().zip(patches).collect());
            }
            Command::Move { id, project } => {
                self.edit("Dipindahkan", id, |f| f.projects = project.into_iter().collect())?;
            }
            Command::Prioritize { id, priority } => {
                self.edit("Prioritas diubah", id, |f| f.priority = priority)?;
            }
            Command::Update { id, title, note, status, tags, due, repeat } => {
                let repeat = match repeat.as_deref().map(str::trim) {
                    None => None,
                    Some("") => Some(None),
                    Some(text) => Some(Some(parser::repetition(text).ok_or(StoreError::UnknownRepetition)?)),
                };
                let schema = self.store.schema()?;
                self.edit("Diubah", id, |f| {
                    f.title = title.map_or_else(|| f.title.clone(), |t| t.trim().to_owned());
                    f.note = note.unwrap_or_else(|| f.note.clone());
                    f.tags = tags.unwrap_or_else(|| f.tags.clone());
                    if let Some(When { date, time }) = due {
                        let time = parse_clock(time);
                        if time.is_none()
                            && f.due.as_ref().and_then(Due::local).is_some_and(|d| d.1.is_some())
                        {
                            // `reschedule` would keep the old time.
                            f.due = None;
                        }
                        f.reschedule(date, time);
                    }
                    if let Some(rule) = repeat {
                        if let (Some(rule), None) = (&rule, &f.due) {
                            f.set_due(Some(Due::on(rule.first(today))));
                        }
                        f.recurrence = rule.map(|r| r.to_string()).unwrap_or_default();
                    }
                    if status.is_some() && f.status != status {
                        f.status = status;
                        // `Done` the checkbox always follows `Done` the status.
                        f.done = f.status.as_deref() == Some("Done");
                        if !schema.is_complete(f) {
                            f.set_due(f.due.clone());
                        }
                    }
                })?;
            }
            Command::Undo => {
                let Some((label, step)) = self.undo.pop() else { return Ok(Value::Null) };
                match step {
                    Undo::Created(id) => self.store.discard_created(&id)?,
                    Undo::Edited(patches) => self.store.apply(&patches)?,
                }
                return Ok(json!(label));
            }
            Command::Details => {
                return Ok(json!({
                    "problems": self.store.problems()?, "conflicts": self.store.conflicts()?,
                }));
            }
            Command::DropFailed { id } => self.store.drop_failed(&id)?,
            Command::Retry | Command::Refresh => {}
        }
        Ok(Value::Null)
    }

    pub fn agenda(&self) -> Result<Agenda, StoreError> {
        let now = Local::now();
        let mut reminders: Vec<Reminder> = self.store.active()?.into_iter().filter_map(reminder).collect();
        reminders.retain(|r| r.at > now);
        reminders.sort_by_key(|r| r.at);
        Ok(Agenda { today: self.store.counts(now.date_naive())?.today, reminders })
    }

    fn context(&self) -> Result<parser::Context, StoreError> {
        let schema = self.store.schema()?;
        let open = |p: &crate::model::Project| {
            !p.status.as_ref().is_some_and(|s| schema.complete_projects.contains(s))
        };
        let options = |name: &str| schema.properties.get(name).cloned().unwrap_or_default();
        Ok(parser::Context {
            projects: self.store.projects()?.into_iter().filter(open).map(|p| (p.id, p.name)).collect(),
            tags: options("Tags"),
            priorities: options("Prioritas"),
        })
    }

    fn project_name<'a>(&self, id: &str, context: &'a parser::Context) -> Option<&'a str> {
        context.projects.iter().find(|(project, _)| project == id).map(|(_, name)| name.as_str())
    }

    fn edit(&mut self, verb: &str, id: String, change: impl FnOnce(&mut Fields)) -> Result<(), StoreError> {
        let patch = self.store.edit(&id, change)?;
        let label = format!("{verb}: {}", self.title(&id)?);
        self.remember_edits(label, vec![(id, patch)]);
        Ok(())
    }

    fn title(&self, id: &str) -> Result<String, StoreError> {
        Ok(self.store.task(id)?.ok_or(StoreError::NoSuchTask)?.fields.title)
    }

    fn remember_edits(&mut self, label: String, patches: Vec<(String, Patch)>) {
        if patches.iter().any(|(_, patch)| !patch.is_empty()) {
            self.remember(label, Undo::Edited(patches));
        }
    }

    fn remember(&mut self, label: String, step: Undo) {
        self.undo.push((label, step));
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
    }
}

/// The new task. What the text says wins over what the open view suggests.
fn compose(parsed: Parsed, view: View, today: NaiveDate) -> Fields {
    let mut fields = Fields::new(&parsed.title);
    fields.projects = parsed.project.into_iter().collect();
    fields.tags = parsed.tags;
    fields.priority = parsed.priority;
    fields.recurrence = parsed.recurrence.map(|r| r.to_string()).unwrap_or_default();
    let mut date = parsed.date;
    match view {
        View::Today => date = date.or(Some(today)),
        View::Waiting => fields.status = Some("Waiting for".into()),
        View::Project(id) if fields.projects.is_empty() => fields.projects = vec![id],
        _ => {}
    }
    if let Some(date) = date {
        fields.set_due(Some(Due::at(date, parsed.time)));
    }
    fields
}

fn reminder(task: Task) -> Option<Reminder> {
    let (date, time) = task.fields.due?.local()?;
    let at = date.and_time(time?).and_local_timezone(Local).earliest()?;
    Some(Reminder { id: task.id, title: task.fields.title, at })
}

fn parse_clock(time: Option<String>) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(&time?, "%H:%M").ok()
}

fn clock(time: NaiveTime) -> String {
    time.format("%H:%M").to_string()
}

fn row(task: Task) -> Row {
    let due = task.fields.due.as_ref().and_then(|d| d.local());
    let repeats = task.fields.recurrence.parse::<Rule>().map(|rule| rule.describe());
    Row {
        date: due.map(|(date, _)| date),
        time: due.and_then(|(_, time)| time).map(clock),
        repeats: repeats.unwrap_or_else(|()| task.fields.recurrence.clone()),
        task,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> (App, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!("picu-app-{}.db", uuid::Uuid::new_v4()));
        (App::new(Store::open(&path).unwrap()), path)
    }

    fn call(app: &mut App, command: Value) -> Value {
        app.run(serde_json::from_value(command).unwrap()).unwrap()
    }

    fn view(app: &mut App, kind: &str) -> Vec<Value> {
        call(app, json!({ "cmd": "view", "view": { "kind": kind } })).as_array().unwrap().clone()
    }

    #[test]
    fn every_action_can_be_undone() {
        let (mut app, path) = app();
        let id =
            call(&mut app, json!({ "cmd": "add", "text": "a", "view": { "kind": "inbox" } }))["id"].clone();
        let original = view(&mut app, "inbox");
        for command in [
            json!({ "cmd": "complete", "id": id }),
            json!({ "cmd": "reschedule", "ids": [id], "date": "2030-01-01", "time": "14:00" }),
            json!({ "cmd": "move", "id": id, "project": "p1" }),
            json!({ "cmd": "prioritize", "id": id, "priority": "Tinggi" }),
            json!({ "cmd": "update", "id": id, "due": { "date": "2030-01-01", "time": "14:00" } }),
            json!({ "cmd": "update", "id": id, "title": "b", "note": "n", "status": "Waiting for", "tags": ["x"] }),
        ] {
            call(&mut app, command.clone());
            assert_ne!(view(&mut app, "inbox"), original, "{command}");
            assert!(call(&mut app, json!({ "cmd": "undo" })).is_string());
            assert_eq!(view(&mut app, "inbox"), original, "{command}");
        }
        call(&mut app, json!({ "cmd": "undo" }));
        assert_eq!(view(&mut app, "inbox"), Vec::<Value>::new());
        assert_eq!(call(&mut app, json!({ "cmd": "undo" })), Value::Null);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn bulk_reschedule_is_one_undo_step() {
        let (mut app, path) = app();
        let ids: Vec<Value> = (0..3)
            .map(|i| {
                call(&mut app, json!({ "cmd": "add", "text": format!("t{i}"), "view": { "kind": "today" } }))
                    ["id"]
                    .clone()
            })
            .collect();
        assert_eq!(view(&mut app, "today").len(), 3);
        call(&mut app, json!({ "cmd": "reschedule", "ids": ids, "date": null, "time": null }));
        assert_eq!(view(&mut app, "today").len(), 0);
        call(&mut app, json!({ "cmd": "undo" }));
        assert_eq!(view(&mut app, "today").len(), 3);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn the_form_sets_and_clears_the_due_date() {
        let (mut app, path) = app();
        let id =
            call(&mut app, json!({ "cmd": "add", "text": "a", "view": { "kind": "inbox" } }))["id"].clone();
        let mut set = |change: Value| {
            let mut command = json!({ "cmd": "update", "id": id });
            command.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
            call(&mut app, command);
            let row = view(&mut app, "inbox").remove(0);
            (row["date"].clone(), row["time"].clone(), row["status"].clone())
        };
        let timed = (json!("2030-01-01"), json!("14:00"), json!("Backlog"));
        assert_eq!(set(json!({ "due": { "date": "2030-01-01", "time": "14:00" } })), timed);
        // Saving other fields leaves it alone.
        assert_eq!(set(json!({ "title": "b" })), timed);
        let all_day = (json!("2030-01-01"), Value::Null, json!("Backlog"));
        assert_eq!(set(json!({ "due": { "date": "2030-01-01", "time": null } })), all_day);
        let none = (Value::Null, Value::Null, json!("Not started"));
        assert_eq!(set(json!({ "due": { "date": null, "time": null } })), none);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn status_edits_keep_the_done_checkbox_consistent() {
        let (mut app, path) = app();
        let id =
            call(&mut app, json!({ "cmd": "add", "text": "a", "view": { "kind": "inbox" } }))["id"].clone();
        let set = |app: &mut App, status: &str| {
            call(app, json!({ "cmd": "update", "id": id, "status": status }));
            app.store.task(id.as_str().unwrap()).unwrap().unwrap().fields
        };
        assert!(set(&mut app, "Done").done);
        let delegated = set(&mut app, "Delegate");
        assert!(!delegated.done && delegated.status.as_deref() == Some("Delegate"));
        assert!(!set(&mut app, "In progress").done);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn typed_text_wins_over_the_open_view() {
        let (mut app, path) = app();
        let today = Local::now().date_naive();
        let mut add = |text: &str, view: Value| {
            let added = call(&mut app, json!({ "cmd": "add", "text": text, "view": view }));
            app.store.task(added["id"].as_str().unwrap()).unwrap().unwrap().fields
        };
        let due = |f: &Fields| f.due.as_ref().and_then(|d| d.local()).map(|(date, _)| date);
        let plain = add("a", json!({ "kind": "today" }));
        assert_eq!((due(&plain), plain.status.as_deref()), (Some(today), Some("Backlog")));
        let dated = add("a besok tiap hari", json!({ "kind": "today" }));
        assert_eq!((due(&dated), dated.recurrence.as_str()), (today.succ_opt(), "FREQ=DAILY"));
        assert_eq!(add("a", json!({ "kind": "project", "arg": "p1" })).projects, ["p1"]);
        let waiting = add("a besok", json!({ "kind": "waiting" }));
        assert_eq!(waiting.status.as_deref(), Some("Waiting for"));

        let empty: Command =
            serde_json::from_value(json!({ "cmd": "add", "text": "besok p1", "view": { "kind": "inbox" } }))
                .unwrap();
        // No priorities are known yet, so only the date is taken out.
        assert!(app.run(empty).is_ok());
        let empty: Command =
            serde_json::from_value(json!({ "cmd": "add", "text": "besok", "view": { "kind": "inbox" } }))
                .unwrap();
        assert!(matches!(app.run(empty), Err(StoreError::EmptyTitle)));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn agenda_lists_active_timed_tasks_still_to_come() {
        let (mut app, path) = app();
        let add = |app: &mut App, text: &str| {
            call(app, json!({ "cmd": "add", "text": text, "view": { "kind": "inbox" } }))["id"].clone()
        };
        add(&mut app, "later lusa jam 9");
        add(&mut app, "sooner besok jam 9");
        add(&mut app, "all day besok");
        add(&mut app, "past 2020-01-01 jam 9");
        let done = add(&mut app, "done besok jam 9");
        call(&mut app, json!({ "cmd": "complete", "id": done }));
        let agenda = app.agenda().unwrap();
        let titles: Vec<_> = agenda.reminders.iter().map(|r| r.title.as_str()).collect();
        assert_eq!((titles, agenda.today), (vec!["sooner", "later"], 1));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn completing_a_repeating_task_makes_the_next_one_and_undo_takes_it_back() {
        let (mut app, path) = app();
        let text = "Laporan 2099-01-05 jam 9 tiap senin";
        let added = call(&mut app, json!({ "cmd": "add", "text": text, "view": { "kind": "inbox" } }));
        let id = &added["id"];
        let before = view(&mut app, "inbox");
        let complete = json!({ "cmd": "complete", "id": id });

        let done = call(&mut app, complete.clone());
        let next = &done["next"];
        assert_eq!(next["date"], "2099-01-12");
        assert_eq!(next["time"], "09:00");
        assert_eq!(next["repeats"], "tiap senin");
        assert_eq!((&next["title"], &next["status"]), (&json!("Laporan"), &json!("Backlog")));
        assert_eq!((view(&mut app, "inbox").len(), view(&mut app, "completed").len()), (1, 1));

        call(&mut app, json!({ "cmd": "undo" }));
        assert_eq!(view(&mut app, "inbox"), before);

        // Again, then reopened from the list: same next task, and it goes away the same way.
        assert_eq!(call(&mut app, complete.clone())["next"]["id"], next["id"]);
        call(&mut app, json!({ "cmd": "reopen", "id": id }));
        assert_eq!(view(&mut app, "inbox"), before);

        // A next task that was worked with stays, and completing again adds no second one.
        call(&mut app, complete.clone());
        call(&mut app, json!({ "cmd": "update", "id": next["id"], "note": "mulai dicicil" }));
        call(&mut app, json!({ "cmd": "reopen", "id": id }));
        assert_eq!(view(&mut app, "inbox").len(), 2);
        assert_eq!(call(&mut app, complete)["next"]["id"], next["id"]);
        assert_eq!(view(&mut app, "inbox").len(), 1);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_series_ends_or_changes_as_asked() {
        let (mut app, path) = app();
        let mut add = |text: &str| {
            call(&mut app, json!({ "cmd": "add", "text": text, "view": { "kind": "inbox" } }))["id"].clone()
        };
        let (plain, given_up, stopped, custom) = (add("a"), add("b tiap hari"), add("c tiap hari"), add("d"));
        call(&mut app, json!({ "cmd": "update", "id": given_up, "status": "Decluter" }));
        call(&mut app, json!({ "cmd": "update", "id": stopped, "repeat": "" }));
        assert_eq!(call(&mut app, json!({ "cmd": "complete", "id": stopped }))["next"], Value::Null);

        // Repeating needs a date to start from.
        call(&mut app, json!({ "cmd": "update", "id": plain, "repeat": "tiap hari" }));
        let row = view(&mut app, "inbox").into_iter().find(|r| r["id"] == plain).unwrap();
        assert_eq!(row["date"], json!(Local::now().date_naive()));
        let bad = json!({ "cmd": "update", "id": plain, "repeat": "kadang" });
        let bad = app.run(serde_json::from_value(bad).unwrap());
        assert!(matches!(bad, Err(StoreError::UnknownRepetition)));
        // Any way of getting to Done counts.
        call(&mut app, json!({ "cmd": "update", "id": plain, "status": "Done" }));

        app.store.edit(custom.as_str().unwrap(), |f| f.recurrence = "FREQ=DAILY;COUNT=3".into()).unwrap();
        let done = call(&mut app, json!({ "cmd": "complete", "id": custom }));
        assert_eq!(done, json!({ "next": null, "unknown_rule": true }));

        let left: Vec<_> = view(&mut app, "inbox").iter().map(|r| r["title"].clone()).collect();
        assert_eq!(left, ["a"]);
        std::fs::remove_file(path).unwrap();
    }
}
