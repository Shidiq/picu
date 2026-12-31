//! Local SQLite storage. This is the only thing the UI reads and writes.
//!
//! Invariant: a task's visible fields are always its last known Notion values (`base`)
//! overlaid with its queued outbox patches, in order. Remote updates only replace `base`,
//! so they can never drop a local change that has not been sent.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, Days, Local, NaiveDate, Utc};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::model::{Fields, Patch, Project, Schema, Task};
use crate::notion::RemotePage;
use crate::recurrence::Rule;

const MIGRATIONS: &[&str] = &[
    "
CREATE TABLE tasks (
    id TEXT PRIMARY KEY,
    page_id TEXT UNIQUE,
    client_id TEXT,
    url TEXT,
    fields TEXT NOT NULL,
    base TEXT,
    edited_at TEXT,
    pushed_at INTEGER NOT NULL DEFAULT 0,
    completed_at INTEGER,
    created_at INTEGER NOT NULL,
    hidden TEXT
) STRICT;
CREATE INDEX tasks_client_id ON tasks (client_id);
CREATE TABLE outbox (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id TEXT NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    op TEXT NOT NULL CHECK (op IN ('create', 'update', 'trash')),
    patch TEXT NOT NULL,
    sent_at INTEGER,
    misses INTEGER NOT NULL DEFAULT 0,
    attempts INTEGER NOT NULL DEFAULT 0,
    not_before INTEGER NOT NULL DEFAULT 0,
    failed TEXT
) STRICT;
CREATE INDEX outbox_task ON outbox (task_id, seq);
CREATE TABLE projects (id TEXT PRIMARY KEY, json TEXT NOT NULL) STRICT;
CREATE TABLE conflicts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id TEXT NOT NULL,
    title TEXT NOT NULL,
    field TEXT NOT NULL,
    kept TEXT NOT NULL,
    overwritten TEXT NOT NULL,
    at INTEGER NOT NULL
) STRICT;
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
",
    "
-- The task that follows this one in a repeating series.
ALTER TABLE tasks ADD COLUMN next_id TEXT;
",
    "
-- One Todoist item per task, with at most one command on its way. See `todoist`.
-- No foreign key: the item must still be deleted after its task is gone.
CREATE TABLE todoist (
    task_id TEXT PRIMARY KEY,
    item_id TEXT UNIQUE,
    sent TEXT,
    command TEXT,
    command_at INTEGER,
    failed TEXT,
    removed_at INTEGER,
    deleted_on TEXT
) STRICT;
",
];

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("Database lokal bermasalah: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("Data lokal tidak terbaca: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Judul tugas tidak boleh kosong")]
    EmptyTitle,
    #[error("Pengulangan tidak dikenali. Contoh: tiap senin, setiap 2 minggu, tiap tanggal 5")]
    UnknownRepetition,
    #[error("Subtugas hanya bisa satu tingkat")]
    TooDeep,
    #[error("Tugas tidak ditemukan")]
    NoSuchTask,
    #[error("Pertemuan tidak ditemukan")]
    NoSuchLecture,
    #[error("Halaman Kuliah tidak aktif")]
    LecturesOff,
    #[error("Hanya tugas yang dibuat di aplikasi ini yang bisa dibatalkan")]
    NotCreatedHere,
    #[error("Database lokal dibuat oleh versi aplikasi yang lebih baru")]
    TooNew,
}

type Result<T, E = StoreError> = std::result::Result<T, E>;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", content = "arg", rename_all = "snake_case")]
pub enum View {
    Inbox,
    /// Active tasks due today or earlier.
    Today,
    /// Active tasks due in the 7 days after today.
    Upcoming,
    Waiting,
    /// Every active task.
    All,
    /// A project or an area; both are Project Tracker rows.
    Project(String),
    /// Completed in the last 7 days.
    Completed,
    Search(String),
}

/// Active tasks per view, for the sidebar.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Counts {
    pub inbox: u32,
    pub today: u32,
    pub upcoming: u32,
    pub waiting: u32,
    pub all: u32,
    pub projects: BTreeMap<String, u32>,
    /// Completed tasks per project, however long ago.
    pub done: BTreeMap<String, u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Conflict {
    pub task_id: String,
    pub title: String,
    pub field: String,
    pub kept: Value,
    pub overwritten: Value,
    pub at: i64,
}

/// A change Notion refused for good. It stays queued until edited or retried.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Problem {
    pub task_id: String,
    pub title: String,
    pub reason: String,
    /// The task never reached Notion, so giving up the change deletes it.
    pub is_new: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Op {
    Create,
    Update,
    Trash,
}

#[derive(Debug)]
pub(crate) struct Entry {
    pub seq: i64,
    pub task_id: String,
    pub op: Op,
    /// Set once a request may have reached Notion: the outcome is unknown until verified.
    pub sent_at: Option<i64>,
    pub misses: u32,
    pub attempts: u32,
}

pub struct Store {
    pub(crate) conn: Connection,
}

pub(crate) fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

/// Opens a database and brings it up to date.
pub(crate) fn connect(path: &Path, migrations: &[&str]) -> Result<Connection> {
    let mut conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    // FULL plus fullfsync: a saved task survives power loss, not just a crash.
    conn.pragma_update(None, "synchronous", "FULL")?;
    conn.pragma_update(None, "fullfsync", true)?;
    conn.pragma_update(None, "foreign_keys", true)?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version: u32 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let pending = migrations.get(version as usize..).ok_or(StoreError::TooNew)?;
    for sql in pending {
        tx.execute_batch(sql)?;
    }
    if !pending.is_empty() {
        tx.pragma_update(None, "user_version", migrations.len() as u32)?;
    }
    tx.commit()?;
    Ok(conn)
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Store { conn: connect(path, MIGRATIONS)? })
    }

    pub(crate) fn write<T>(&mut self, f: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    /// Leaves the next task of every series to Picu on the Mac. Two devices that both made it would
    /// make it twice: their pages can be on the way at the same time, or carry different dates.
    pub fn follow(&mut self) -> Result<()> {
        if self.follows()? { Ok(()) } else { self.set_meta("follows", &true) }
    }

    pub fn follows(&self) -> Result<bool> {
        Ok(self.meta("follows")?.unwrap_or_default())
    }

    // ---- local changes -------------------------------------------------------------

    /// Saves a new task and queues it for Notion. Returns its ID.
    pub fn create(&mut self, mut fields: Fields) -> Result<String> {
        fields.title = fields.title.trim().to_owned();
        if fields.title.is_empty() {
            return Err(StoreError::EmptyTitle);
        }
        if fields.status.is_none() {
            fields.set_due(fields.due.clone());
        }
        let id = Uuid::new_v4().to_string();
        self.write(|tx| insert_new(tx, &id, &fields))?;
        Ok(id)
    }

    /// Applies `change` and queues only the fields it altered. Returns the patch that undoes it.
    pub fn edit(&mut self, id: &str, change: impl FnOnce(&mut Fields)) -> Result<Patch> {
        self.write(|tx| edit(tx, id, change))
    }

    /// Edits several tasks, all or none. Returns the undo patch of each.
    pub fn edit_all(&mut self, ids: &[String], change: impl Fn(&mut Fields)) -> Result<Vec<Patch>> {
        self.write(|tx| ids.iter().map(|id| edit(tx, id, &change)).collect())
    }

    /// Like [`Store::edit`], for a task with subtasks: active ones are closed and moved along with it.
    /// Returns the undo patch of every task involved, `id` first.
    pub fn edit_family(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut Fields),
    ) -> Result<Vec<(String, Patch)>> {
        self.write(|tx| edit_family(tx, id, change))
    }

    /// Applies undo patches, all or none.
    pub fn apply(&mut self, patches: &[(String, Patch)]) -> Result<()> {
        self.write(|tx| {
            for (id, patch) in patches {
                let restored = fields_of(tx, id)?.overlay(patch)?;
                edit(tx, id, |f| *f = restored)?;
            }
            Ok(())
        })
    }

    /// Gives up on a change Notion refused. A task that never reached Notion is deleted with it.
    pub fn drop_failed(&mut self, id: &str) -> Result<()> {
        self.write(|tx| {
            let op: Option<String> = tx
                .query_row("SELECT op FROM outbox WHERE task_id = ?1 AND failed IS NOT NULL", [id], |r| {
                    r.get(0)
                })
                .optional()?;
            match op.as_deref() {
                None => return Ok(()),
                Some("create") => tx.execute("DELETE FROM tasks WHERE id = ?1", [id])?,
                Some(_) => {
                    tx.execute("DELETE FROM outbox WHERE task_id = ?1 AND failed IS NOT NULL", [id])?
                }
            };
            if op.as_deref() == Some("create") {
                return Ok(());
            }
            let before = fields_of(tx, id)?;
            rebase(tx, id, now_ms())?;
            withdraw_next(tx, id, &before)
        })
    }

    /// Undoes a creation: forgets the task if it was never sent, otherwise queues its page for trash.
    pub fn discard_created(&mut self, id: &str) -> Result<()> {
        self.write(|tx| discard(tx, id))
    }

    /// Puts permanently failed changes back in the queue.
    pub fn retry_failed(&mut self) -> Result<()> {
        self.conn.execute(
            "UPDATE outbox SET failed = NULL, attempts = 0, not_before = 0 WHERE failed IS NOT NULL",
            [],
        )?;
        Ok(())
    }

    // ---- reads ---------------------------------------------------------------------

    pub fn task(&self, id: &str) -> Result<Option<Task>> {
        let schema = self.schema()?;
        let row = self.conn.query_row(&format!("{SELECT_TASK} WHERE id = ?1"), [id], read_row).optional()?;
        row.map(|r| r.into_task(&schema)).transpose()
    }

    /// The visible task that a `parent` field means.
    pub fn parent(&self, parent: &str) -> Result<Option<Task>> {
        let sql = format!("{SELECT_TASK} WHERE (id = ?1 OR page_id = ?1) AND hidden IS NULL");
        let row = self.conn.query_row(&sql, [parent], read_row).optional()?;
        row.map(|r| r.into_task(&self.schema()?)).transpose()
    }

    /// Every visible task that is a step of another one, completed ones included, oldest first.
    pub fn subtasks(&self) -> Result<Vec<Task>> {
        let schema = self.schema()?;
        let mut stmt = self.conn.prepare_cached(&format!(
            "{SELECT_TASK} WHERE hidden IS NULL AND json_extract(fields, '$.parent') IS NOT NULL
             ORDER BY created_at, id"
        ))?;
        let rows = stmt.query_map([], read_row)?;
        rows.map(|row| row?.into_task(&schema)).collect()
    }

    /// The task that took over when a repeating task was completed.
    pub fn next_of(&self, id: &str) -> Result<Option<Task>> {
        let next: Option<String> = self
            .conn
            .query_row("SELECT next_id FROM tasks WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .flatten();
        next.map_or(Ok(None), |next| self.task(&next))
    }

    pub fn view(&self, view: &View, today: NaiveDate) -> Result<Vec<Task>> {
        let schema = self.schema()?;
        self.select(self.visible(&schema)?, &schema, view, today)
    }

    /// The part of `tasks`, all visible ones, that belongs to a view, in its order.
    pub(crate) fn select(
        &self,
        mut tasks: Vec<Task>,
        schema: &Schema,
        view: &View,
        today: NaiveDate,
    ) -> Result<Vec<Task>> {
        if let View::Search(query) = view {
            let projects = self.projects()?;
            let needle = query.trim().to_lowercase();
            let hit = |s: &str| s.to_lowercase().contains(&needle);
            let named: Vec<&str> = projects.iter().filter(|p| hit(&p.name)).map(|p| p.id.as_str()).collect();
            tasks.retain(|Task { fields: f, .. }| {
                !needle.is_empty()
                    && (hit(&f.title)
                        || hit(&f.note)
                        || f.tags.iter().any(|t| hit(t))
                        || f.projects.iter().any(|id| named.contains(&id.as_str())))
            });
        } else {
            tasks.retain(|task| shows(view, task, today));
        }
        let priorities = schema.properties.get("Prioritas").cloned().unwrap_or_default();
        let rank = |t: &Task| {
            let index = t.fields.priority.as_ref().and_then(|p| priorities.iter().position(|o| o == p));
            index.unwrap_or(usize::MAX)
        };
        match view {
            View::Completed => tasks.sort_by_key(|t| std::cmp::Reverse(t.completed_at)),
            _ => tasks.sort_by_cached_key(|t| {
                // The deadline of a range is its last day, so a long one does not cover what is due today.
                let due = t.fields.due.as_ref().and_then(|d| {
                    let (date, time) = d.local()?;
                    Some((d.until().unwrap_or(date), time))
                });
                (t.complete, due.is_none(), due, rank(t), t.created_at, t.id.clone())
            }),
        }
        Ok(tasks)
    }

    pub fn counts(&self, today: NaiveDate) -> Result<Counts> {
        let mut counts = Counts::default();
        for task in self.visible(&self.schema()?)? {
            counts.inbox += u32::from(shows(&View::Inbox, &task, today));
            counts.today += u32::from(shows(&View::Today, &task, today));
            counts.upcoming += u32::from(shows(&View::Upcoming, &task, today));
            counts.waiting += u32::from(shows(&View::Waiting, &task, today));
            counts.all += u32::from(shows(&View::All, &task, today));
            let per_project = if task.complete { &mut counts.done } else { &mut counts.projects };
            for project in &task.fields.projects {
                *per_project.entry(project.clone()).or_default() += 1;
            }
        }
        Ok(counts)
    }

    pub fn active(&self) -> Result<Vec<Task>> {
        let mut tasks = self.visible(&self.schema()?)?;
        tasks.retain(|task| !task.complete);
        Ok(tasks)
    }

    pub(crate) fn visible(&self, schema: &Schema) -> Result<Vec<Task>> {
        let mut stmt = self.conn.prepare_cached(&format!("{SELECT_TASK} WHERE hidden IS NULL"))?;
        let rows = stmt.query_map([], read_row)?;
        rows.map(|row| row?.into_task(schema)).collect()
    }

    pub fn projects(&self) -> Result<Vec<Project>> {
        let mut stmt = self.conn.prepare_cached("SELECT json FROM projects")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut projects = Vec::new();
        for json in rows {
            projects.push(serde_json::from_str::<Project>(&json?)?);
        }
        projects.sort_by_key(|p| p.name.to_lowercase());
        Ok(projects)
    }

    pub fn conflicts(&self) -> Result<Vec<Conflict>> {
        conflicts(&self.conn, "task_id")
    }

    pub fn problems(&self) -> Result<Vec<Problem>> {
        let mut stmt = self.conn.prepare(
            "SELECT o.task_id, json_extract(t.fields, '$.title'), o.failed, o.op = 'create'
             FROM outbox o JOIN tasks t ON t.id = o.task_id WHERE o.failed IS NOT NULL ORDER BY o.seq",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Problem { task_id: r.get(0)?, title: r.get(1)?, reason: r.get(2)?, is_new: r.get(3)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Tasks with changes that have not been confirmed by Notion.
    pub fn pending(&self) -> Result<u32> {
        Ok(self.conn.query_row("SELECT COUNT(DISTINCT task_id) FROM outbox", [], |r| r.get(0))?)
    }

    pub fn schema(&self) -> Result<Schema> {
        Ok(meta(&self.conn, "schema")?.unwrap_or_default())
    }

    // ---- used by the sync engine -----------------------------------------------------

    pub(crate) fn meta<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        meta(&self.conn, key)
    }

    pub(crate) fn set_meta(&mut self, key: &str, value: &impl Serialize) -> Result<()> {
        set_meta(&self.conn, key, value)
    }

    /// The oldest entry that may be sent now. Later entries of a task wait for its first one.
    pub(crate) fn next_entry(&self, now: i64) -> Result<Option<Entry>> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT seq, task_id, op, sent_at, misses, attempts FROM outbox o
                 WHERE failed IS NULL AND not_before <= ?1
                   AND seq = (SELECT MIN(seq) FROM outbox WHERE task_id = o.task_id)
                 ORDER BY seq LIMIT 1",
            )?
            .query_row([now], |r| {
                Ok(Entry {
                    seq: r.get(0)?,
                    task_id: r.get(1)?,
                    op: match r.get::<_, String>(2)?.as_str() {
                        "create" => Op::Create,
                        "trash" => Op::Trash,
                        _ => Op::Update,
                    },
                    sent_at: r.get(3)?,
                    misses: r.get(4)?,
                    attempts: r.get(5)?,
                })
            })
            .optional()?)
    }

    /// When the earliest delayed entry becomes sendable.
    pub(crate) fn next_due(&self) -> Result<Option<i64>> {
        Ok(self.conn.query_row(
            "SELECT MIN(not_before) FROM outbox o WHERE failed IS NULL
               AND seq = (SELECT MIN(seq) FROM outbox WHERE task_id = o.task_id)",
            [],
            |r| r.get(0),
        )?)
    }

    /// `None` if the user withdrew the entry in the meantime.
    pub(crate) fn patch(&self, seq: i64) -> Result<Option<Patch>> {
        let json: Option<String> =
            self.conn.query_row("SELECT patch FROM outbox WHERE seq = ?1", [seq], |r| r.get(0)).optional()?;
        Ok(json.map(|j| serde_json::from_str(&j)).transpose()?)
    }

    /// Freezes the entry before its request leaves, so a crash cannot hide that it was sent.
    /// Returns the exact patch to send, or `None` if the user withdrew it in the meantime.
    pub(crate) fn mark_sent(&mut self, seq: i64) -> Result<Option<Patch>> {
        let json: Option<String> = self
            .conn
            .query_row(
                "UPDATE outbox SET sent_at = ?2, misses = 0 WHERE seq = ?1 RETURNING patch",
                params![seq, now_ms()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(json.map(|j| serde_json::from_str(&j)).transpose()?)
    }

    /// Replaces the queued parent `from`, or drops it from the entry. `false` if it is no longer queued.
    pub(crate) fn settle_parent(&mut self, entry: &Entry, from: &Value, to: Option<String>) -> Result<bool> {
        self.write(|tx| {
            let json: Option<String> = tx
                .query_row("SELECT patch FROM outbox WHERE seq = ?1", [entry.seq], |r| r.get(0))
                .optional()?;
            let Some(json) = json else { return Ok(false) };
            let mut patch: Patch = serde_json::from_str(&json)?;
            if patch.get("parent") != Some(from) {
                return Ok(false);
            }
            match to {
                Some(id) => patch.insert("parent".into(), id.into()),
                None => patch.remove("parent"),
            };
            tx.execute(
                "UPDATE outbox SET patch = ?2 WHERE seq = ?1",
                params![entry.seq, serde_json::to_string(&patch)?],
            )?;
            rebase(tx, &entry.task_id, now_ms())?;
            Ok(true)
        })
    }

    /// Notion definitely did not apply the request: make the entry editable again and
    /// fold in whatever was queued behind it. If that is the trash, there is nothing left to send
    /// here, and without a page not even a task.
    pub(crate) fn unsend(&mut self, seq: i64) -> Result<()> {
        self.write(|tx| {
            let entry: Option<(String, String, String, bool)> = tx
                .query_row(
                    "UPDATE outbox SET sent_at = NULL, misses = 0 WHERE seq = ?1
                     RETURNING task_id, op, patch, EXISTS (
                         SELECT 1 FROM outbox t WHERE t.task_id = outbox.task_id AND t.op = 'trash')",
                    [seq],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            let Some((task_id, op, json, discarded)) = entry else { return Ok(()) };
            if discarded {
                let sql = if op == "create" {
                    "DELETE FROM tasks WHERE id = (SELECT task_id FROM outbox WHERE seq = ?1)"
                } else {
                    "DELETE FROM outbox WHERE seq = ?1"
                };
                tx.execute(sql, [seq])?;
                return Ok(());
            }
            let later: Option<(i64, String)> = tx
                .query_row(
                    "SELECT seq, patch FROM outbox WHERE task_id = ?1 AND seq > ?2 AND op = 'update'",
                    params![task_id, seq],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((later_seq, later_json)) = later {
                let mut patch: Patch = serde_json::from_str(&json)?;
                patch.extend(serde_json::from_str::<Patch>(&later_json)?);
                tx.execute(
                    "UPDATE outbox SET patch = ?2 WHERE seq = ?1",
                    params![seq, serde_json::to_string(&patch)?],
                )?;
                tx.execute("DELETE FROM outbox WHERE seq = ?1", [later_seq])?;
            }
            Ok(())
        })
    }

    /// Drops a discarded task once its page no longer exists.
    pub(crate) fn forget(&mut self, task_id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM tasks WHERE id = ?1", [task_id])?;
        Ok(())
    }

    pub(crate) fn delay(&mut self, seq: i64, until: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE outbox SET attempts = attempts + 1, not_before = ?2 WHERE seq = ?1",
            params![seq, until],
        )?;
        Ok(())
    }

    pub(crate) fn miss(&mut self, seq: i64, until: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE outbox SET misses = misses + 1, not_before = ?2 WHERE seq = ?1",
            params![seq, until],
        )?;
        Ok(())
    }

    pub(crate) fn fail(&mut self, seq: i64, reason: &str) -> Result<()> {
        self.conn.execute("UPDATE outbox SET failed = ?2 WHERE seq = ?1", params![seq, reason])?;
        Ok(())
    }

    /// Notion confirmed the entry; `page` is the page as Notion now has it.
    pub(crate) fn finish(&mut self, entry: &Entry, page: &RemotePage) -> Result<()> {
        self.write(|tx| {
            absorb_into(tx, &entry.task_id, page)?;
            tx.execute("DELETE FROM outbox WHERE seq = ?1", [entry.seq])?;
            tx.execute("UPDATE tasks SET pushed_at = ?2 WHERE id = ?1", params![entry.task_id, now_ms()])?;
            rebase(tx, &entry.task_id, now_ms())
        })
    }

    /// Takes over an authoritative copy of a page (a direct read, not a query result).
    pub(crate) fn absorb(&mut self, task_id: &str, page: &RemotePage) -> Result<()> {
        self.write(|tx| absorb_into(tx, task_id, page))
    }

    /// Applies one batch of query results. Rows that may predate our own last write are
    /// skipped; the overlap of the next pull brings them back. Returns whether there was anything new:
    /// that overlap repeats rows all the time, and each needless write costs a flush to disk.
    pub(crate) fn apply_query(&mut self, pages: &[RemotePage], grace: Duration) -> Result<bool> {
        self.write(|tx| {
            let mut changed = false;
            for page in pages {
                let known: Option<(String, Option<String>, i64, bool)> = tx
                    .prepare_cached(
                        "SELECT id, edited_at, pushed_at,
                                hidden IS NULL AND (page_id, url, base, edited_at) IS (?1, ?3, ?4, ?5)
                         FROM tasks WHERE page_id = ?1 OR (page_id IS NULL AND client_id = ?2)",
                    )?
                    .query_row(
                        params![
                            page.id,
                            page.client_id,
                            page.url,
                            serde_json::to_string(&page.fields)?,
                            page.last_edited
                        ],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )
                    .optional()?;
                let Some((id, edited_at, pushed_at, same)) = known else {
                    insert_remote(tx, page)?;
                    changed = true;
                    continue;
                };
                let stale = edited_at.is_some_and(|at| at > page.last_edited)
                    || now_ms() - pushed_at < grace.as_millis() as i64;
                if !stale && !same {
                    absorb_into(tx, &id, page)?;
                    changed = true;
                }
            }
            Ok(changed)
        })
    }

    /// Returns whether anything differs from what was there.
    pub(crate) fn replace_projects(&mut self, projects: &[Project]) -> Result<bool> {
        let by_id = |mut projects: Vec<Project>| {
            projects.sort_by(|a, b| a.id.cmp(&b.id));
            projects
        };
        if by_id(self.projects()?) == by_id(projects.to_vec()) {
            return Ok(false);
        }
        self.write(|tx| {
            tx.execute("DELETE FROM projects", [])?;
            let mut insert = tx.prepare("INSERT INTO projects (id, json) VALUES (?1, ?2)")?;
            for p in projects {
                insert.execute(params![p.id, serde_json::to_string(p)?])?;
            }
            Ok(true)
        })
    }

    /// `(task ID, page ID)` of every visible active task that exists in Notion.
    pub(crate) fn active_pages(&self) -> Result<Vec<(String, String)>> {
        let schema = self.schema()?;
        let mut stmt =
            self.conn.prepare(&format!("{SELECT_TASK} WHERE hidden IS NULL AND page_id IS NOT NULL"))?;
        let mut out = Vec::new();
        for row in stmt.query_map([], read_row)? {
            let task = row?.into_task(&schema)?;
            if let (false, Some(page_id)) = (task.complete, task.page_id) {
                out.push((task.id, page_id));
            }
        }
        Ok(out)
    }

    /// Hides a task whose page is gone, unless it still carries unsent changes.
    pub(crate) fn hide(&mut self, task_id: &str, reason: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE tasks SET hidden = ?2
             WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM outbox WHERE task_id = ?1)",
            params![task_id, reason],
        )?;
        Ok(())
    }
}

const SELECT_TASK: &str = "SELECT id, page_id, client_id, url, fields, completed_at, created_at FROM tasks";

/// Search is matched separately because it needs project names.
pub(crate) fn shows(view: &View, task: &Task, today: NaiveDate) -> bool {
    let f = &task.fields;
    let due = f.due.as_ref().and_then(|d| d.local()).map(|(date, _)| date);
    let active = !task.complete;
    match view {
        View::Inbox => active && f.projects.is_empty(),
        View::Today => active && due.is_some_and(|d| d <= today),
        View::Upcoming => active && due.is_some_and(|d| d > today && d <= today + Days::new(7)),
        View::Waiting => active && f.status.as_deref() == Some("Waiting for"),
        View::All => active,
        View::Project(id) => active && f.projects.contains(id),
        View::Completed => {
            let week_ago = now_ms() - 7 * 24 * 3600 * 1000;
            task.complete && task.completed_at.is_some_and(|t| t >= week_ago)
        }
        View::Search(_) => false,
    }
}

struct TaskRow {
    id: String,
    page_id: Option<String>,
    client_id: Option<String>,
    url: Option<String>,
    fields: String,
    completed_at: Option<i64>,
    created_at: i64,
}

fn read_row(r: &Row) -> rusqlite::Result<TaskRow> {
    Ok(TaskRow {
        id: r.get(0)?,
        page_id: r.get(1)?,
        client_id: r.get(2)?,
        url: r.get(3)?,
        fields: r.get(4)?,
        completed_at: r.get(5)?,
        created_at: r.get(6)?,
    })
}

impl TaskRow {
    fn into_task(self, schema: &Schema) -> Result<Task> {
        let fields: Fields = serde_json::from_str(&self.fields)?;
        Ok(Task {
            complete: schema.is_complete(&fields),
            id: self.id,
            page_id: self.page_id,
            client_id: self.client_id,
            url: self.url,
            fields,
            completed_at: self.completed_at,
            created_at: self.created_at,
        })
    }
}

/// The conflict log, newest first. `owner` is the column that says whose value it was.
pub(crate) fn conflicts(conn: &Connection, owner: &str) -> Result<Vec<Conflict>> {
    let sql = format!("SELECT {owner}, title, field, kept, overwritten, at FROM conflicts ORDER BY id DESC");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get(5)?))
    })?;
    rows.map(|row| {
        let (task_id, title, field, kept, overwritten, at) = row?;
        Ok(Conflict {
            task_id,
            title,
            field,
            kept: serde_json::from_str(&kept)?,
            overwritten: serde_json::from_str(&overwritten)?,
            at,
        })
    })
    .collect()
}

pub(crate) fn meta<T: DeserializeOwned>(conn: &Connection, key: &str) -> Result<Option<T>> {
    let json: Option<String> = conn
        .prepare_cached("SELECT value FROM meta WHERE key = ?1")?
        .query_row([key], |r| r.get(0))
        .optional()?;
    Ok(json.map(|j| serde_json::from_str(&j)).transpose()?)
}

pub(crate) fn set_meta(conn: &Connection, key: &str, value: &impl Serialize) -> Result<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, serde_json::to_string(value)?],
    )?;
    Ok(())
}

fn fields_of(tx: &Transaction, id: &str) -> Result<Fields> {
    let json: String = tx
        .query_row("SELECT fields FROM tasks WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .ok_or(StoreError::NoSuchTask)?;
    Ok(serde_json::from_str(&json)?)
}

fn edit(tx: &Transaction, id: &str, change: impl FnOnce(&mut Fields)) -> Result<Patch> {
    let before = fields_of(tx, id)?;
    let mut after = before.clone();
    change(&mut after);
    if after.title.trim().is_empty() && !before.title.trim().is_empty() {
        return Err(StoreError::EmptyTitle);
    }
    let patch = before.diff(&after);
    if !patch.is_empty() {
        queue_update(tx, id, &patch)?;
        rebase(tx, id, now_ms())?;
        withdraw_next(tx, id, &before)?;
    }
    Ok(after.diff(&before))
}

fn edit_family(tx: &Transaction, id: &str, change: impl FnOnce(&mut Fields)) -> Result<Vec<(String, Patch)>> {
    let schema: Schema = meta(tx, "schema")?.unwrap_or_default();
    let before = fields_of(tx, id)?;
    let mut undo = vec![(id.to_owned(), edit(tx, id, change)?)];
    let after = fields_of(tx, id)?;
    let closed = !schema.is_complete(&before) && schema.is_complete(&after);
    let moved = before.projects != after.projects;
    if !closed && !moved {
        return Ok(undo);
    }
    let mut stmt = tx.prepare(
        "SELECT t.id, t.fields FROM tasks t JOIN tasks p ON p.id = ?1
         WHERE t.hidden IS NULL AND t.id <> p.id
           AND json_extract(t.fields, '$.parent') IN (p.id, p.page_id)",
    )?;
    let steps: Vec<(String, String)> =
        stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    for (step, fields) in steps {
        if schema.is_complete(&serde_json::from_str(&fields)?) {
            continue;
        }
        let patch = edit(tx, &step, |f| {
            if closed {
                (f.status, f.done) = (after.status.clone(), after.done);
            }
            if moved {
                f.projects = after.projects.clone();
            }
        })?;
        undo.push((step, patch));
    }
    Ok(undo)
}

/// Completes a task that was ticked elsewhere. One that is gone or already closed stays as it is.
pub(crate) fn complete(tx: &Transaction, id: &str) -> Result<()> {
    let schema: Schema = meta(tx, "schema")?.unwrap_or_default();
    let json: Option<String> = tx
        .query_row("SELECT fields FROM tasks WHERE id = ?1 AND hidden IS NULL", [id], |r| r.get(0))
        .optional()?;
    let Some(json) = json else { return Ok(()) };
    if !schema.is_complete(&serde_json::from_str(&json)?) {
        edit_family(tx, id, Fields::complete)?;
    }
    Ok(())
}

fn insert_new(tx: &Transaction, id: &str, fields: &Fields) -> Result<()> {
    tx.execute(
        "INSERT INTO tasks (id, client_id, fields, created_at) VALUES (?1, ?1, '{}', ?2)",
        params![id, now_ms()],
    )?;
    enqueue(tx, id, "create", &fields.to_patch())?;
    rebase(tx, id, now_ms())
}

/// Takes back a task created here: forgets it if it was never sent, otherwise queues its page for trash.
fn discard(tx: &Transaction, id: &str) -> Result<()> {
    let client_id: Option<String> = tx
        .query_row("SELECT client_id FROM tasks WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .ok_or(StoreError::NoSuchTask)?;
    if client_id.as_deref() != Some(id) {
        return Err(StoreError::NotCreatedHere);
    }
    let never_sent = tx
        .query_row(
            "SELECT 1 FROM outbox WHERE task_id = ?1 AND op = 'create' AND sent_at IS NULL",
            [id],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if never_sent {
        tx.execute("DELETE FROM tasks WHERE id = ?1", [id])?;
        return Ok(());
    }
    tx.execute("DELETE FROM outbox WHERE task_id = ?1 AND sent_at IS NULL", [id])?;
    enqueue(tx, id, "trash", &Patch::new())?;
    tx.execute("UPDATE tasks SET hidden = 'discarded' WHERE id = ?1", [id])?;
    Ok(())
}

/// Creates the next task of a series when one was done at `at`. `Delegate` and `Decluter` end
/// a series, and so does a rule that is over or not understood.
///
/// The new ID follows from the finished task and the date, so a completion that is seen again
/// (after restoring an old database, say) leads to the same task and never to a second one.
fn create_next(tx: &Transaction, id: &str, fields: &Fields, at: i64) -> Result<()> {
    if !(fields.done || fields.status.as_deref() == Some("Done")) || meta(tx, "follows")? == Some(true) {
        return Ok(());
    }
    let Ok(rule) = fields.recurrence.parse::<Rule>() else { return Ok(()) };
    let done_on = DateTime::from_timestamp_millis(at).unwrap_or_default().with_timezone(&Local).date_naive();
    let due = fields.due.as_ref().and_then(|d| d.local()).map_or(done_on, |(date, _)| date);
    let Some(date) = rule.next(due, due.max(done_on)) else { return Ok(()) };

    // Duplicating a page in Notion copies its Client ID; the page ID tells such twins apart.
    let origin: String = tx.query_row(
        "SELECT CASE WHEN client_id IS NOT NULL AND page_id IS NOT NULL
                       AND EXISTS (SELECT 1 FROM tasks o WHERE o.client_id = t.client_id AND o.id <> t.id)
                     THEN page_id ELSE COALESCE(client_id, page_id, id) END
         FROM tasks t WHERE id = ?1",
        [id],
        |r| r.get(0),
    )?;
    // A next task that was taken back keeps its ID, hence the attempt number.
    for attempt in 0.. {
        let name = format!("picu:{origin}:{date}:{attempt}");
        let next = Uuid::new_v5(&Uuid::NAMESPACE_OID, name.as_bytes()).to_string();
        let known: Option<(String, Option<String>)> = tx
            .query_row("SELECT id, hidden FROM tasks WHERE id = ?1 OR client_id = ?1", [&next], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        let next = match known {
            Some((_, Some(_hidden))) => continue,
            Some((known, None)) => known,
            None => {
                insert_new(tx, &next, &fields.repeated(date, rule.pinned(due).to_string()))?;
                next
            }
        };
        tx.execute("UPDATE tasks SET next_id = ?2 WHERE id = ?1", params![id, next])?;
        break;
    }
    Ok(())
}

/// Reopening a task here takes back the next one, unless that one has been worked with since.
fn withdraw_next(tx: &Transaction, id: &str, before: &Fields) -> Result<()> {
    let schema: Schema = meta(tx, "schema")?.unwrap_or_default();
    if !schema.is_complete(before) || schema.is_complete(&fields_of(tx, id)?) {
        return Ok(());
    }
    let next: Option<(String, String)> = tx
        .query_row(
            "SELECT id, fields FROM tasks WHERE hidden IS NULL AND client_id = id
               AND id = (SELECT next_id FROM tasks WHERE id = ?1)",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    tx.execute("UPDATE tasks SET next_id = NULL WHERE id = ?1", [id])?;
    let Some((next, fields)) = next else { return Ok(()) };
    let fields: Fields = serde_json::from_str(&fields)?;
    let untouched = fields.due.as_ref().and_then(|d| d.local()).is_some_and(|(date, _)| {
        // The same parent may be written as a local ID in one and as a page ID in the other.
        let parent = fields.parent.clone();
        Fields { parent, ..before.repeated(date, fields.recurrence.clone()) } == fields
    });
    if untouched { discard(tx, &next) } else { Ok(()) }
}

fn enqueue(tx: &Transaction, id: &str, op: &str, patch: &Patch) -> Result<()> {
    tx.execute(
        "INSERT INTO outbox (task_id, op, patch) VALUES (?1, ?2, ?3)",
        params![id, op, serde_json::to_string(patch)?],
    )?;
    Ok(())
}

/// Merges into the task's unsent entry, so a burst of edits becomes one request.
fn queue_update(tx: &Transaction, id: &str, patch: &Patch) -> Result<()> {
    let unsent: Option<(i64, String)> = tx
        .query_row(
            "SELECT seq, patch FROM outbox
             WHERE task_id = ?1 AND sent_at IS NULL AND op IN ('create', 'update')",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((seq, json)) = unsent else {
        return enqueue(tx, id, "update", patch);
    };
    let mut merged: Patch = serde_json::from_str(&json)?;
    merged.extend(patch.clone());
    tx.execute(
        "UPDATE outbox SET patch = ?2, failed = NULL, attempts = 0, not_before = 0 WHERE seq = ?1",
        params![seq, serde_json::to_string(&merged)?],
    )?;
    Ok(())
}

fn patches(tx: &Transaction, id: &str) -> Result<Vec<Patch>> {
    let mut stmt = tx.prepare_cached("SELECT patch FROM outbox WHERE task_id = ?1 ORDER BY seq")?;
    let rows = stmt.query_map([id], |r| r.get::<_, String>(0))?;
    rows.map(|json| Ok(serde_json::from_str(&json?)?)).collect()
}

/// Recomputes the visible fields from `base` and the outbox. `at` dates a new completion.
fn rebase(tx: &Transaction, id: &str, at: i64) -> Result<()> {
    let schema: Schema = meta(tx, "schema")?.unwrap_or_default();
    let (old, base, completed_at): (String, Option<String>, Option<i64>) =
        tx.query_row("SELECT fields, base, completed_at FROM tasks WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
    let known = old != "{}";
    let old: Fields = serde_json::from_str(&old)?;
    let mut fields: Fields = base.map(|b| serde_json::from_str(&b)).transpose()?.unwrap_or_default();
    for patch in patches(tx, id)? {
        fields = fields.overlay(&patch)?;
    }
    let completed_at = match (schema.is_complete(&old), schema.is_complete(&fields)) {
        (_, false) => None,
        (true, true) => completed_at.or(Some(at)),
        (false, true) => Some(at),
    };
    tx.execute(
        "UPDATE tasks SET fields = ?2, completed_at = ?3 WHERE id = ?1",
        params![id, serde_json::to_string(&fields)?, completed_at],
    )?;
    // A row that was only just inserted has no earlier state: nobody saw it being completed.
    if known && !schema.is_complete(&old) && schema.is_complete(&fields) {
        create_next(tx, id, &fields, at)?;
    }
    Ok(())
}

fn insert_remote(tx: &Transaction, page: &RemotePage) -> Result<()> {
    tx.execute(
        "INSERT INTO tasks (id, fields, created_at) VALUES (?1, '{}', ?2)",
        params![page.id, millis(&page.created)],
    )?;
    tx.execute("UPDATE tasks SET client_id = ?2 WHERE id = ?1", params![page.id, page.client_id])?;
    absorb_into(tx, &page.id, page)?;

    // Made by Picu on another device, and done there before this one ever saw it. Whatever is older than
    // the last pull is history, and so is a twin: a copy made in Notion, which has the same Client ID.
    let cursor: Option<DateTime<Utc>> = meta(tx, "pull_cursor")?;
    let new = cursor.is_some_and(|at| millis(&page.created) >= at.timestamp_millis());
    let twin = "SELECT count(*) > 1 FROM tasks WHERE client_id = ?1";
    if new && page.client_id.is_some() && !tx.query_row(twin, [&page.client_id], |r| r.get(0))? {
        create_next(tx, &page.id, &page.fields, millis(&page.last_edited))?;
    }
    Ok(())
}

/// Makes `page` the task's new base and logs remote values that a queued change will overwrite.
fn absorb_into(tx: &Transaction, id: &str, page: &RemotePage) -> Result<()> {
    let (known_page, base): (Option<String>, Option<String>) =
        tx.query_row("SELECT page_id, base FROM tasks WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    if known_page.is_none() {
        // The create went through even if its response was lost.
        tx.execute("DELETE FROM outbox WHERE task_id = ?1 AND op = 'create'", [id])?;
    }
    if let Some(base) = base {
        let base = serde_json::from_str::<Fields>(&base)?.to_patch();
        let remote = page.fields.to_patch();
        let queued = patches(tx, id)?;
        for (field, theirs) in &remote {
            let ours: Vec<&Value> = queued.iter().filter_map(|p| p.get(field)).collect();
            let Some(kept) = ours.last() else { continue };
            if base.get(field) != Some(theirs) && !ours.contains(&theirs) {
                tx.execute(
                    "INSERT INTO conflicts (task_id, title, field, kept, overwritten, at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![id, page.fields.title, field, kept.to_string(), theirs.to_string(), now_ms()],
                )?;
            }
        }
    }
    // A task being discarded stays hidden while its trash request is queued.
    tx.execute(
        "UPDATE tasks SET page_id = ?2, url = ?3, base = ?4, edited_at = ?5,
             hidden = CASE WHEN EXISTS (SELECT 1 FROM outbox WHERE task_id = ?1 AND op = 'trash')
                           THEN hidden END
         WHERE id = ?1",
        params![id, page.id, page.url, serde_json::to_string(&page.fields)?, page.last_edited],
    )?;
    rebase(tx, id, millis(&page.last_edited))
}

fn millis(timestamp: &str) -> i64 {
    DateTime::parse_from_rfc3339(timestamp).map_or_else(|_| now_ms(), |t| t.timestamp_millis())
}
