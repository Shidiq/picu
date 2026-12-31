//! Everything a UI can ask for, as one serializable command set over the local store.

use chrono::{DateTime, Local, NaiveDate, NaiveTime};
use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::lectures::Lectures;
use crate::model::{Due, Fields, Patch, Task};
use crate::notion::PARENT;
use crate::parser::{self, Parsed};
use crate::recurrence::Rule;
use crate::store::{Store, StoreError, View, shows};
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
        /// Makes it a subtask of this task, in the same project unless the text names one.
        #[serde(default)]
        parent: Option<String>,
        /// The lecture it comes from, which then says that it has an assignment.
        #[serde(default)]
        lecture: Option<String>,
    },
    /// The subtasks of a task, completed ones last.
    Subtasks {
        id: String,
    },
    /// Open projects and areas by name, best match first.
    FindProject {
        query: String,
    },
    /// Active tasks that `id` can become a subtask of, best match first.
    FindParent {
        id: String,
        query: String,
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
        /// Empty to remove it.
        priority: Option<String>,
        tags: Option<Vec<String>>,
        /// Empty for the Inbox.
        projects: Option<Vec<String>>,
        /// Empty to make it a task of its own.
        parent: Option<String>,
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
    /// The Kuliah page, `week` weeks away from the current one.
    Lectures {
        week: i32,
    },
    /// Held, or planned again if it already was.
    MarkLecture {
        id: String,
    },
    /// Only the fields that are present change.
    EditLecture {
        id: String,
        status: Option<String>,
        topic: Option<String>,
        note: Option<String>,
        /// Empty to remove it.
        mode: Option<String>,
        assignment: Option<bool>,
    },
    /// Gives up changes that cannot be sent.
    DropLecture {
        id: String,
    },
    Retry,
    Refresh,
}

/// A complete due date: no `date` clears it, no `time` makes it all-day. `end` is the last of several whole days, and
/// means nothing next to a `time`.
#[derive(Clone, Debug, Deserialize)]
pub struct When {
    date: Option<NaiveDate>,
    time: Option<String>,
    end: Option<NaiveDate>,
}

impl Command {
    /// What the sync engine should hear once the command succeeded.
    pub fn signal(&self) -> Option<Signal> {
        match self {
            Command::Sidebar
            | Command::View { .. }
            | Command::Parse { .. }
            | Command::Subtasks { .. }
            | Command::FindProject { .. }
            | Command::FindParent { .. }
            | Command::Lectures { .. }
            | Command::MarkLecture { .. }
            | Command::EditLecture { .. }
            | Command::DropLecture { .. }
            | Command::Details => None,
            Command::Retry => Some(Signal::Retry),
            Command::Refresh => Some(Signal::Focused),
            _ => Some(Signal::Changed),
        }
    }

    /// The same for the engine of the lectures.
    pub fn lecture_signal(&self) -> Option<Signal> {
        match self {
            Command::MarkLecture { .. }
            | Command::EditLecture { .. }
            | Command::DropLecture { .. }
            | Command::Add { lecture: Some(_), .. }
            | Command::Undo => Some(Signal::Changed),
            // Asked for by hand, so it does not matter how long ago the last pull was.
            Command::Retry | Command::Refresh => Some(Signal::Retry),
            _ => None,
        }
    }
}

enum Undo {
    Created(String),
    Edited(Vec<(String, Patch)>),
    Lecture(String, Patch),
    /// A task that was made from a lecture, and what undoes the tick there.
    Assigned(String, String, Patch),
}

/// A task as a list row: dates are already in the system time zone.
#[derive(Serialize)]
struct Row {
    #[serde(flatten)]
    task: Task,
    date: Option<NaiveDate>,
    time: Option<String>,
    /// The last day of a range, which is its deadline.
    until: Option<NaiveDate>,
    /// The repetition in words, or as written when it is not understood. Empty if there is none.
    repeats: String,
    /// Shown right below its parent.
    nested: bool,
    /// Title of the parent, if that is still around.
    parent_title: Option<String>,
    /// Completed and all subtasks.
    steps: (usize, usize),
}

/// A project or a task to pick in the edit form.
#[derive(Serialize)]
struct Choice {
    id: String,
    name: String,
    hint: String,
    /// What the edited task's projects become with this choice.
    projects: Vec<String>,
}

/// Something to announce at a time of day: an active task that is due, or a lecture that ends.
#[derive(Clone, Debug, PartialEq)]
pub struct Reminder {
    pub id: String,
    pub title: String,
    pub body: String,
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
    /// `None` while the Kuliah page is off or its database cannot be opened.
    lectures: Option<Lectures>,
    undo: Vec<(String, Undo)>,
}

impl App {
    pub fn new(store: Store) -> Self {
        App { store, lectures: None, undo: Vec::new() }
    }

    /// Switches the Kuliah page on or off. Off, only what was done to tasks can still be undone.
    pub fn set_lectures(&mut self, lectures: Option<Lectures>) {
        self.lectures = lectures;
        if self.lectures.is_none() {
            self.undo.retain(|(_, step)| !matches!(step, Undo::Lecture(..)));
            for (_, step) in &mut self.undo {
                if let Undo::Assigned(task, ..) = step {
                    *step = Undo::Created(std::mem::take(task));
                }
            }
        }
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
                        // The deadline of a period is its end.
                        let due = p.due.as_ref().map(|d| Due::new(d.end.as_ref().unwrap_or(&d.start), None));
                        json!({
                            "category": p.category, "due": due.and_then(|d| d.local()).map(|(date, _)| date),
                            "done": counts.done.get(&p.id).unwrap_or(&0),
                            "id": p.id, "name": p.name, "area": p.is_area(),
                            "complete": p.status.is_some_and(|s| schema.complete_projects.contains(&s)),
                            "count": counts.projects.get(&p.id).unwrap_or(&0),
                        })
                    })
                    .collect();
                let options = |name: &str| schema.properties.get(name).cloned().unwrap_or_default();
                return Ok(json!({
                    "today": today, "counts": counts, "projects": projects,
                    "subtasks": schema.has(PARENT), "statuses": options("Status"), "priorities": options("Prioritas"), "tags": options("Tags"),
                }));
            }
            Command::View { view } => {
                let schema = self.store.schema()?;
                let all = self.store.visible(&schema)?;
                let mut steps: HashMap<String, (usize, usize)> = HashMap::new();
                for step in &all {
                    let Some(parent) = &step.fields.parent else { continue };
                    let count = steps.entry(parent.clone()).or_default();
                    count.0 += usize::from(step.complete);
                    count.1 += 1;
                }
                // A subtask made before its parent reached Notion still knows it by its local ID.
                let mut titles: HashMap<String, String> = HashMap::new();
                for task in &all {
                    for id in [Some(&task.id), task.page_id.as_ref()].into_iter().flatten() {
                        if steps.contains_key(id) {
                            titles.insert(id.clone(), task.fields.title.clone());
                        }
                    }
                }
                let tasks = self.store.select(all, &schema, &view, today)?;
                let tasks = match view {
                    View::Inbox | View::Waiting | View::All | View::Project(_) => nest(tasks),
                    // Ordered by date or by match, which a parent would break up.
                    _ => tasks.into_iter().map(|task| (task, false)).collect(),
                };
                let mut rows = Vec::new();
                for (task, nested) in tasks {
                    let parent_title = task.fields.parent.as_ref().and_then(|id| titles.get(id)).cloned();
                    let mut ids = vec![&task.id];
                    ids.extend(task.page_id.as_ref().filter(|page| **page != task.id));
                    let counts = ids.into_iter().filter_map(|id| steps.get(id));
                    let steps = counts.fold((0, 0), |sum, n| (sum.0 + n.0, sum.1 + n.1));
                    rows.push(Row { nested, parent_title, steps, ..row(task) });
                }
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
            Command::Add { text, ignored, view, parent, lecture } => {
                let context = self.context()?;
                let parsed = parser::parse(&text, &ignored, Local::now().naive_local(), &context);
                let mut fields = compose(parsed, view, today);
                if let Some(parent) = parent {
                    let parent = self.usable_parent(&parent, None)?;
                    if fields.projects.is_empty() {
                        fields.projects = parent.fields.projects;
                    }
                    fields.parent = Some(parent.page_id.unwrap_or(parent.id));
                }
                let title = fields.title.clone();
                let place = fields.projects.first().and_then(|id| self.project_name(id, &context));
                let id = self.store.create(fields)?;
                let mut added = json!({ "id": id, "title": title, "place": place.unwrap_or("Inbox") });
                let mut step = Undo::Created(id.clone());
                if let Some(lecture) = lecture {
                    // The task is safe by now. Reporting an error would only make the user add it again.
                    match self.lectures().and_then(|l| l.edit(&lecture, &patch([("assignment", Some(true))])))
                    {
                        Ok(undo) => step = Undo::Assigned(id, lecture, undo),
                        Err(error) => added["warning"] = error.to_string().into(),
                    }
                }
                self.remember(format!("Ditambahkan: {title}"), step);
                return Ok(added);
            }
            Command::Subtasks { id } => {
                let parent = self.store.task(&id)?.ok_or(StoreError::NoSuchTask)?;
                let mut steps = self.store.subtasks()?;
                steps.retain(|step| step.fields.parent.as_ref().is_some_and(|p| parent.is(p)));
                steps.sort_by_key(|step| step.complete);
                return Ok(json!(steps.into_iter().map(row).collect::<Vec<_>>()));
            }
            Command::FindProject { query } => {
                let projects = self.store.projects()?;
                let area = |id: &str| projects.iter().any(|p| p.id == id && p.is_area());
                let open = self.context()?.projects;
                let hits = if query.trim().is_empty() {
                    open.iter().collect()
                } else {
                    parser::ranked(&query, open.iter().map(|p| (p, p.1.as_str())))
                };
                let choice = |(id, name): &(String, String)| Choice {
                    id: id.clone(),
                    name: name.clone(),
                    hint: if area(id) { "area" } else { "proyek" }.into(),
                    projects: vec![id.clone()],
                };
                return Ok(json!(hits.into_iter().map(choice).collect::<Vec<_>>()));
            }
            Command::FindParent { id, query } => {
                let task = self.store.task(&id)?.ok_or(StoreError::NoSuchTask)?;
                let context = self.context()?;
                let mut tasks = self.store.active()?;
                tasks.retain(|t| t.id != id && t.fields.parent.is_none() && !t.fields.title.is_empty());
                // Without a query: the same project first, then the newest.
                let elsewhere = |t: &Task| t.fields.projects != task.fields.projects;
                tasks.sort_by_key(|t| (elsewhere(t), std::cmp::Reverse(t.created_at)));
                let mut hits: Vec<&Task> = if query.trim().is_empty() {
                    tasks.iter().collect()
                } else {
                    parser::ranked(&query, tasks.iter().map(|t| (t, t.fields.title.as_str())))
                };
                hits.truncate(8);
                let choice = |t: &Task| Choice {
                    id: t.page_id.clone().unwrap_or_else(|| t.id.clone()),
                    name: t.fields.title.clone(),
                    hint: match t.fields.projects.first() {
                        Some(project) => self.project_name(project, &context).unwrap_or_default().into(),
                        None => "Inbox".into(),
                    },
                    projects: t.fields.projects.clone(),
                };
                return Ok(json!(hits.into_iter().map(choice).collect::<Vec<_>>()));
            }
            Command::Complete { id } => {
                self.edit("Selesai", id.clone(), Fields::complete)?;
                let next = self.store.next_of(&id)?.map(row);
                let recurrence = self.store.task(&id)?.map(|t| t.fields.recurrence).unwrap_or_default();
                let unknown = !recurrence.is_empty() && recurrence.parse::<Rule>().is_err();
                let elsewhere = !recurrence.is_empty() && !unknown && self.store.follows()?;
                return Ok(json!({ "next": next, "unknown_rule": unknown, "elsewhere": elsewhere }));
            }
            Command::Reopen { id } => self.edit("Dibuka lagi", id, Fields::reopen)?,
            Command::Reschedule { ids, date, time } => {
                let time = parse_clock(time);
                let patches = self.store.edit_all(&ids, |f| f.reschedule(date, time))?;
                let label = match ids.as_slice() {
                    [id] => format!("Dijadwalkan ulang: {}", self.title(id)?),
                    many => format!("{} tugas dijadwalkan ulang", many.len()),
                };
                self.remember_edits(label, ids.into_iter().zip(patches).collect());
            }
            Command::Move { id, project } => {
                self.edit("Dipindahkan", id, |f| f.projects = project.into_iter().collect())?;
            }
            Command::Prioritize { id, priority } => {
                self.edit("Prioritas diubah", id, |f| f.priority = priority)?;
            }
            Command::Update { id, title, note, status, priority, tags, projects, parent, due, repeat } => {
                let repeat = match repeat.as_deref().map(str::trim) {
                    None => None,
                    Some("") => Some(None),
                    Some(text) => Some(Some(parser::repetition(text).ok_or(StoreError::UnknownRepetition)?)),
                };
                let parent = match parent.as_deref() {
                    None => None,
                    Some("") => Some(None),
                    Some(parent) => {
                        let parent = self.usable_parent(parent, Some(&id))?;
                        Some(Some(parent.page_id.unwrap_or(parent.id)))
                    }
                };
                let schema = self.store.schema()?;
                self.edit("Diubah", id, |f| {
                    f.title = title.map_or_else(|| f.title.clone(), |t| t.trim().to_owned());
                    f.note = note.unwrap_or_else(|| f.note.clone());
                    f.tags = tags.unwrap_or_else(|| f.tags.clone());
                    f.projects = projects.unwrap_or_else(|| f.projects.clone());
                    f.parent = parent.unwrap_or_else(|| f.parent.clone());
                    if let Some(priority) = priority {
                        f.priority = Some(priority).filter(|p| !p.is_empty());
                    }
                    if let Some(When { date, time, end }) = due {
                        match (date, parse_clock(time)) {
                            (Some(date), None) => f.set_due(Some(Due::days(date, end))),
                            (date, time) => f.reschedule(date, time),
                        }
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
                    Undo::Lecture(id, patch) => drop(self.lectures()?.edit(&id, &patch)?),
                    Undo::Assigned(task, id, patch) => {
                        self.store.discard_created(&task)?;
                        self.lectures()?.edit(&id, &patch)?;
                    }
                }
                return Ok(json!(label));
            }
            Command::Details => {
                let mut conflicts = self.store.conflicts()?;
                for conflict in conflicts.iter_mut().filter(|c| c.field == "parent") {
                    for value in [&mut conflict.kept, &mut conflict.overwritten] {
                        if let Some(parent) = value.as_str().map(|id| self.store.parent(id)).transpose()? {
                            *value = parent.map_or("Tugas tidak ditemukan".into(), |p| p.fields.title.into());
                        }
                    }
                }
                let mut details = json!({ "problems": self.store.problems()?, "conflicts": conflicts });
                // Trouble with the lectures is shown among them and must not hide the tasks.
                if let Some(lectures) = &self.lectures {
                    let read = || Ok::<_, StoreError>((lectures.problems()?, lectures.conflicts()?));
                    details["lectures"] = match read() {
                        Ok((problems, conflicts)) => json!({ "problems": problems, "conflicts": conflicts }),
                        Err(error) => json!({ "problems": [], "conflicts": [], "error": error.to_string() }),
                    };
                }
                return Ok(details);
            }
            Command::Lectures { week } => return Ok(json!(self.lectures()?.page(Local::now(), week)?)),
            Command::MarkLecture { id } => {
                let (status, undo) = self.lectures()?.mark(&id)?;
                self.remember_lecture(status, id, undo)?;
                return Ok(json!({ "status": status }));
            }
            Command::EditLecture { id, status, topic, note, mode, assignment } => {
                let mut change = patch([("status", status), ("topic", topic), ("note", note)]);
                change.extend(patch([("assignment", assignment)]));
                if let Some(mode) = mode {
                    change.insert("mode".into(), json!(Some(mode).filter(|m| !m.is_empty())));
                }
                let undo = self.lectures()?.edit(&id, &change)?;
                self.remember_lecture("Kuliah diubah", id, undo)?;
            }
            Command::DropLecture { id } => self.lectures()?.drop_changes(&id)?,
            Command::DropFailed { id } => self.store.drop_failed(&id)?,
            Command::Retry | Command::Refresh => {}
        }
        Ok(Value::Null)
    }

    pub fn agenda(&self) -> Result<Agenda, StoreError> {
        let now = Local::now();
        let active = self.store.active()?;
        let today = active.iter().filter(|task| shows(&View::Today, task, now.date_naive())).count() as u32;
        let mut reminders: Vec<Reminder> = active.into_iter().filter_map(reminder).collect();
        reminders.retain(|r| r.at > now);
        // Trouble with the lectures must not cost anyone the reminder of a task.
        let lectures = self.lectures.as_ref().and_then(|l| l.reminders(now).ok());
        reminders.extend(lectures.unwrap_or_default());
        reminders.sort_by_key(|r| r.at);
        Ok(Agenda { today, reminders })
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
        let patches = self.store.edit_family(&id, change)?;
        let label = format!("{verb}: {}", self.title(&id)?);
        self.remember_edits(label, patches);
        Ok(())
    }

    /// The task meant by `parent`, if `child` (or a new task) can go below it: one level deep, no circles.
    fn usable_parent(&self, parent: &str, child: Option<&str>) -> Result<Task, StoreError> {
        let task = self.store.parent(parent)?.ok_or(StoreError::NoSuchTask)?;
        let nested = match &task.fields.parent {
            Some(above) => self.store.parent(above)?.is_some(),
            None => false,
        };
        let child = child.map(|id| self.store.task(id)?.ok_or(StoreError::NoSuchTask)).transpose()?;
        let has_steps = match &child {
            Some(child) => {
                let steps = self.store.subtasks()?;
                steps.iter().any(|step| step.fields.parent.as_ref().is_some_and(|p| child.is(p)))
            }
            None => false,
        };
        if nested || has_steps || child.is_some_and(|child| child.id == task.id) {
            return Err(StoreError::TooDeep);
        }
        Ok(task)
    }

    fn lectures(&mut self) -> Result<&mut Lectures, StoreError> {
        self.lectures.as_mut().ok_or(StoreError::LecturesOff)
    }

    fn remember_lecture(&mut self, verb: &str, id: String, undo: Patch) -> Result<(), StoreError> {
        if !undo.is_empty() {
            let label = format!("{verb}: {}", self.lectures()?.name(&id)?);
            self.remember(label, Undo::Lecture(id, undo));
        }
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

/// Puts subtasks right below their parent, one level deep. Only Notion can nest deeper or in circles;
/// such tasks stay on the top level, so that none goes missing.
fn nest(tasks: Vec<Task>) -> Vec<(Task, bool)> {
    let mut position = HashMap::new();
    for (i, task) in tasks.iter().enumerate() {
        position.insert(task.id.clone(), i);
        position.extend(task.page_id.clone().map(|page| (page, i)));
    }
    let parents: Vec<Option<usize>> = tasks
        .iter()
        .map(|task| task.fields.parent.as_ref().and_then(|parent| position.get(parent).copied()))
        .collect();
    let above = |i: usize| parents[i].filter(|parent| parents[*parent].is_none());
    let mut order: Vec<(usize, bool, Task)> = tasks
        .into_iter()
        .enumerate()
        .map(|(i, task)| (above(i).unwrap_or(i), above(i).is_some(), task))
        .collect();
    order.sort_by_key(|(top, nested, _)| (*top, *nested));
    order.into_iter().map(|(_, nested, task)| (task, nested)).collect()
}

fn reminder(task: Task) -> Option<Reminder> {
    let (date, time) = task.fields.due?.local()?;
    let at = date.and_time(time?).and_local_timezone(Local).earliest()?;
    let body = format!("Jatuh tempo pukul {}", at.format("%H.%M"));
    Some(Reminder { id: task.id, title: task.fields.title, body, at })
}

/// The fields that have a value.
fn patch<T: Into<Value>, const N: usize>(fields: [(&str, Option<T>); N]) -> Patch {
    fields.into_iter().filter_map(|(field, value)| Some((field.to_owned(), value?.into()))).collect()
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
        until: task.fields.due.as_ref().and_then(Due::until),
        repeats: repeats.unwrap_or_else(|()| task.fields.recurrence.clone()),
        nested: false,
        parent_title: None,
        steps: (0, 0),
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
            json!({ "cmd": "update", "id": id, "priority": "Sedang" }),
            json!({ "cmd": "update", "id": id, "projects": ["p1"] }),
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
    fn projects_carry_their_progress_and_deadline() {
        let (mut app, path) = app();
        let project = crate::model::Project {
            id: "p1".into(),
            name: "Hibah".into(),
            category: Some("20 RESEARCH".into()),
            status: None,
            due: Some(Due::new("2030-01-01", Some("2030-06-30"))),
        };
        app.store.replace_projects(&[project]).unwrap();
        for text in ["a", "b", "c"] {
            let view = json!({ "kind": "project", "arg": "p1" });
            let id = call(&mut app, json!({ "cmd": "add", "text": text, "view": view }))["id"].clone();
            if text == "a" {
                call(&mut app, json!({ "cmd": "complete", "id": id }));
            }
        }
        let project = call(&mut app, json!({ "cmd": "sidebar" }))["projects"][0].clone();
        assert_eq!((&project["count"], &project["done"]), (&json!(2), &json!(1)));
        assert_eq!((&project["category"], &project["due"]), (&json!("20 RESEARCH"), &json!("2030-06-30")));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn subtasks_sit_below_their_parent_and_follow_it() {
        let (mut app, path) = app();
        let add = |app: &mut App, text: &str, parent: Value| {
            let inbox = json!({ "kind": "inbox" });
            call(app, json!({ "cmd": "add", "text": text, "view": inbox, "parent": parent }))["id"].clone()
        };
        let parent = add(&mut app, "induk", Value::Null);
        add(&mut app, "lain besok", Value::Null);
        let first = add(&mut app, "satu", parent.clone());
        add(&mut app, "dua hari ini", parent.clone());
        let show = |app: &mut App, view: Value| -> Vec<(String, bool)> {
            let rows = call(app, json!({ "cmd": "view", "view": view }));
            let rows = rows.as_array().unwrap().iter();
            rows.map(|r| (r["title"].as_str().unwrap().into(), r["nested"] == true)).collect()
        };
        let is = |rows: &[(&str, bool)]| -> Vec<(String, bool)> {
            rows.iter().map(|(title, nested)| ((*title).to_owned(), *nested)).collect()
        };
        let inbox = json!({ "kind": "inbox" });
        let family = is(&[("lain", false), ("induk", false), ("dua", true), ("satu", true)]);
        assert_eq!(show(&mut app, inbox.clone()), family);
        assert_eq!(show(&mut app, json!({ "kind": "all" })), family);
        // Lists by date stay flat and name the parent instead.
        assert_eq!(view(&mut app, "today")[0]["parent_title"], "induk");

        call(&mut app, json!({ "cmd": "complete", "id": first }));
        assert_eq!(view(&mut app, "inbox")[1]["steps"], json!([1, 2]));
        let steps = call(&mut app, json!({ "cmd": "subtasks", "id": parent }));
        assert_eq!((&steps[0]["title"], &steps[1]["title"]), (&json!("dua"), &json!("satu")));

        // Moving and closing take the active ones along, as one step to undo.
        call(&mut app, json!({ "cmd": "move", "id": parent, "project": "p1" }));
        let project = json!({ "kind": "project", "arg": "p1" });
        assert_eq!(show(&mut app, project.clone()), is(&[("induk", false), ("dua", true)]));
        for close in [
            json!({ "cmd": "complete", "id": parent }),
            json!({ "cmd": "update", "id": parent, "status": "Decluter" }),
        ] {
            call(&mut app, close);
            assert_eq!(show(&mut app, project.clone()), []);
            call(&mut app, json!({ "cmd": "undo" }));
            assert_eq!(show(&mut app, project.clone()).len(), 2);
        }
        let id = add(&mut app, "tiga", parent);
        assert_eq!(app.store.task(id.as_str().unwrap()).unwrap().unwrap().fields.projects, ["p1"]);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn the_form_finds_and_sets_a_parent() {
        let (mut app, path) = app();
        let mut add = |text: &str| {
            call(&mut app, json!({ "cmd": "add", "text": text, "view": { "kind": "inbox" } }))["id"].clone()
        };
        let (haji, kua, bank) = (add("Daftar haji"), add("Verifikasi KUA"), add("Buka tabungan"));
        let find = |app: &mut App, id: &Value, query: &str| -> Vec<Value> {
            let found = call(app, json!({ "cmd": "find_parent", "id": id, "query": query }));
            found.as_array().unwrap().iter().map(|c| c["id"].clone()).collect()
        };
        assert_eq!(find(&mut app, &kua, "dftr hj"), std::slice::from_ref(&haji));
        assert_eq!(find(&mut app, &kua, "").len(), 2, "never the task itself");

        call(&mut app, json!({ "cmd": "update", "id": kua, "parent": haji }));
        let row = view(&mut app, "inbox").into_iter().find(|r| r["id"] == kua).unwrap();
        assert_eq!((&row["nested"], &row["parent_title"]), (&json!(true), &json!("Daftar haji")));
        assert_eq!(find(&mut app, &bank, ""), std::slice::from_ref(&haji), "a subtask is no parent");
        for (id, parent) in [(&bank, &kua), (&haji, &bank), (&bank, &bank)] {
            let deeper = json!({ "cmd": "update", "id": id, "parent": parent });
            let refused = app.run(serde_json::from_value(deeper).unwrap());
            assert!(matches!(refused, Err(StoreError::TooDeep)));
        }
        call(&mut app, json!({ "cmd": "update", "id": kua, "parent": "" }));
        assert!(view(&mut app, "inbox").iter().all(|r| r["parent"].is_null()));
        call(&mut app, json!({ "cmd": "undo" }));
        assert_eq!(view(&mut app, "inbox").iter().filter(|r| r["parent"] == haji).count(), 1);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn odd_nesting_from_notion_hides_nothing() {
        let (mut app, path) = app();
        let mut ids = Vec::new();
        for title in ["a", "b", "c", "d"] {
            ids.push(app.store.create(Fields::new(title)).unwrap());
        }
        // a and b point at each other, c at itself, d at a.
        for (task, parent) in [(0, 1), (1, 0), (2, 2), (3, 0)] {
            app.store.edit(&ids[task], |f| f.parent = Some(ids[parent].clone())).unwrap();
        }
        assert_eq!(view(&mut app, "inbox").len(), 4);
        call(&mut app, json!({ "cmd": "complete", "id": ids[2] }));
        assert_eq!(view(&mut app, "inbox").len(), 3);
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
    fn the_form_sets_changes_and_clears_a_range() {
        let (mut app, path) = app();
        let id =
            call(&mut app, json!({ "cmd": "add", "text": "a", "view": { "kind": "inbox" } }))["id"].clone();
        let row = |app: &mut App| {
            let row = view(app, "inbox").remove(0);
            json!([row["date"], row["until"], row["time"]])
        };
        for (due, expected) in [
            (json!({ "date": "2030-01-01", "end": "2030-01-22" }), json!(["2030-01-01", "2030-01-22", null])),
            // The form is complete: both days are taken as they are.
            (json!({ "date": "2030-01-05", "end": "2030-01-20" }), json!(["2030-01-05", "2030-01-20", null])),
            (json!({ "date": "2030-01-05", "end": "2030-01-05" }), json!(["2030-01-05", null, null])),
            (json!({ "date": "2030-01-05", "end": "2030-01-20" }), json!(["2030-01-05", "2030-01-20", null])),
            (json!({ "date": "2030-01-05", "end": null }), json!(["2030-01-05", null, null])),
            // A time and an end do not go together.
            (
                json!({ "date": "2030-01-05", "time": "14:00", "end": "2030-01-20" }),
                json!(["2030-01-05", null, "14:00"]),
            ),
            (json!({ "date": "2030-01-05", "end": "2030-01-20" }), json!(["2030-01-05", "2030-01-20", null])),
        ] {
            call(&mut app, json!({ "cmd": "update", "id": id, "due": due }));
            assert_eq!(row(&mut app), expected, "{due}");
        }
        // Saving other fields leaves it alone, and rescheduling keeps the deadline.
        call(&mut app, json!({ "cmd": "update", "id": id, "title": "b" }));
        call(&mut app, json!({ "cmd": "reschedule", "ids": [id], "date": "2030-01-08", "time": null }));
        assert_eq!(row(&mut app), json!(["2030-01-08", "2030-01-20", null]));
        call(&mut app, json!({ "cmd": "undo" }));
        assert_eq!(row(&mut app), json!(["2030-01-05", "2030-01-20", null]));
        call(&mut app, json!({ "cmd": "update", "id": id, "due": { "date": null } }));
        assert_eq!(row(&mut app), json!([null, null, null]));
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
        assert_eq!(done, json!({ "next": null, "unknown_rule": true, "elsewhere": false }));

        let left: Vec<_> = view(&mut app, "inbox").iter().map(|r| r["title"].clone()).collect();
        assert_eq!(left, ["a"]);
        std::fs::remove_file(path).unwrap();
    }
}
