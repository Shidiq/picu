//! The Kuliah page: lecture logs and course offerings, kept in `lectures.db` and synced with Notion.
//! Independent of the tasks: own database, own connection, own client, own lock.
//!
//! Picu only changes lectures that exist. It never makes, deletes or moves one, so nothing can be made
//! twice and repeating a write is harmless.
//!
//! What is visible is always `base` (last known Notion values) overlaid with `patch` (changes made here).
//! A pull only replaces `base`. `sent` is the patch on its way: while it is set, a change that returns to
//! the value of `base` must stay queued, because `base` is about to become what was sent.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveTime, TimeDelta};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use crate::app::Reminder;
use crate::model::{Due, Patch};
use crate::notion::{ApiError, Client, from_property, gone, jitter, malformed, names, no_access, rich_text};
use crate::store::{Conflict, StoreError, connect, meta, now_ms, set_meta};
use crate::sync::{Signal, Status, SyncError, Timing};

const PLANNED: &str = "Terjadwal";
const HELD: &str = "Terlaksana";
const ARCHIVED: &str = "Arsip";
const POSTPONED: &str = "Ditunda";
/// `Status` of the offerings that are taught now.
const ACTIVE: &str = "Aktif";
/// Follows `Status` and is written with it, never read: old rows may disagree and stay that way.
const DONE: &str = "Done";
/// How the IDs of these reminders begin. Task IDs are UUIDs, so the two never meet.
pub const REMINDER: &str = "kuliah:";
/// Coming back to the window pulls again only after this long.
const FOCUS: Duration = Duration::from_secs(60);

/// Field, Notion property, Notion type.
type Property = (&'static str, &'static str, &'static str);

const LOG: [Property; 10] = [
    ("title", "Log", "title"),
    ("offering", "Offering", "relation"),
    ("date", "Tanggal", "date"),
    ("number", "Pertemuan ke-", "number"),
    ("material", "Link Materi", "url"),
    ("status", "Status", "select"),
    ("topic", "Topik", "rich_text"),
    ("note", "Catatan Singkat", "rich_text"),
    ("mode", "Mode", "select"),
    ("assignment", "Ada Tugas", "checkbox"),
];
const OFFERING: [Property; 9] = [
    ("name", "Offering", "title"),
    ("class", "Kelas", "select"),
    ("status", "Status", "select"),
    ("schedule", "Jadwal", "rich_text"),
    ("room", "Ruang", "rich_text"),
    ("students", "Jumlah Mahasiswa", "number"),
    ("classroom", "Classroom", "url"),
    ("drive", "Drive Semester", "url"),
    ("period", "Periode", "date"),
];

const MIGRATIONS: &[&str] = &["
CREATE TABLE logs (
    id TEXT PRIMARY KEY,
    url TEXT,
    base TEXT NOT NULL,
    patch TEXT NOT NULL DEFAULT '{}',
    sent TEXT,
    failed TEXT,
    hidden TEXT,
    pushed_at INTEGER NOT NULL DEFAULT 0,
    attempts INTEGER NOT NULL DEFAULT 0,
    not_before INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TABLE offerings (id TEXT PRIMARY KEY, json TEXT NOT NULL) STRICT;
CREATE TABLE conflicts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    log_id TEXT NOT NULL,
    title TEXT NOT NULL,
    field TEXT NOT NULL,
    kept TEXT NOT NULL,
    overwritten TEXT NOT NULL,
    at INTEGER NOT NULL
) STRICT;
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
"];

type Result<T, E = StoreError> = std::result::Result<T, E>;

/// One lecture. Every field maps to one Notion property.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Log {
    pub title: String,
    pub offering: Option<String>,
    pub date: Option<Due>,
    pub number: Option<f64>,
    pub material: Option<String>,
    pub status: Option<String>,
    pub topic: String,
    pub note: String,
    pub mode: Option<String>,
    pub assignment: bool,
}

impl Log {
    fn to_patch(&self) -> Patch {
        match serde_json::to_value(self) {
            Ok(Value::Object(map)) => map,
            _ => unreachable!("Log always serializes to an object"),
        }
    }

    fn overlay(&self, patch: &Patch) -> Result<Log> {
        let mut map = self.to_patch();
        map.extend(patch.clone());
        Ok(serde_json::from_value(Value::Object(map))?)
    }

    fn planned(&self) -> bool {
        self.status.as_deref().is_none_or(|status| status == PLANNED)
    }

    /// When it starts and ends on the local clock. The end has a time only if Notion has one.
    fn span(&self) -> Option<Span> {
        let due = self.date.as_ref()?;
        let (date, time) = due.local()?;
        let end = due.end.as_ref().and_then(|end| Due { start: end.clone(), end: None }.local());
        Some(Span { date, time, end: end.filter(|end| *end >= (date, time)) })
    }
}

struct Span {
    date: NaiveDate,
    time: Option<NaiveTime>,
    end: Option<(NaiveDate, Option<NaiveTime>)>,
}

impl Span {
    fn ends_at(&self) -> Option<DateTime<Local>> {
        let (date, time) = self.end?;
        date.and_time(time?).and_local_timezone(Local).latest()
    }

    /// Without an hour at which it ends, a lecture lasts until its last day is over.
    fn over(&self, now: DateTime<Local>) -> bool {
        match self.ends_at() {
            Some(end) => end <= now,
            None => self.end.map_or(self.date, |(date, _)| date) < now.date_naive(),
        }
    }

    /// The last day, if that is another one. A lecture until midnight ends on the day it began.
    fn until(&self) -> Option<NaiveDate> {
        let (date, time) = self.end?;
        let midnight = time == Some(NaiveTime::MIN) && date == self.date + Days::new(1);
        (date != self.date && !midnight).then_some(date)
    }
}

/// A course in one semester. Only read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Offering {
    #[serde(skip_deserializing)]
    id: String,
    pub name: String,
    pub class: Option<String>,
    pub status: Option<String>,
    /// Free text, shown as it is.
    pub schedule: String,
    pub room: String,
    pub students: Option<f64>,
    pub classroom: Option<String>,
    pub drive: Option<String>,
    pub period: Option<Due>,
}

/// What the page needs to know about the Notion databases, read with every pull.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Schema {
    statuses: Vec<String>,
    modes: Vec<String>,
    /// Lecture Logs itself.
    url: Option<String>,
}

impl Schema {
    /// Options Notion does not have. Writing them would add them to the schema.
    fn unknown(&self, patch: &Patch) -> Vec<String> {
        [("status", &self.statuses), ("mode", &self.modes)]
            .into_iter()
            .filter_map(|(field, known)| Some((patch.get(field)?.as_str()?, known)))
            .filter(|(used, known)| !known.iter().any(|k| k == used))
            .map(|(used, _)| used.to_owned())
            .collect()
    }
}

/// A change that did not arrive and will not without the user.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Problem {
    pub id: String,
    pub title: String,
    pub reason: String,
    /// What was changed here, so that a note is never lost with its page.
    pub changes: Patch,
}

/// A lecture as it is shown.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub id: String,
    pub url: Option<String>,
    /// What the user called it in Notion.
    pub title: String,
    pub course: String,
    /// The page of the course.
    pub offering: Option<String>,
    pub number: Option<f64>,
    pub date: Option<NaiveDate>,
    pub time: Option<String>,
    pub end_time: Option<String>,
    /// Last day of a range.
    pub until: Option<NaiveDate>,
    pub topic: String,
    pub note: String,
    pub room: String,
    pub mode: Option<String>,
    pub status: String,
    pub assignment: bool,
    pub material: Option<String>,
    /// How a task that comes from this lecture begins.
    pub task: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Day {
    pub date: NaiveDate,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Course {
    #[serde(flatten)]
    pub offering: Offering,
    /// Lectures that took place.
    pub held: usize,
}

/// Every lecture that still has to take place, whatever its week. Oldest first, those without a date by number.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Open {
    pub overdue: Vec<Row>,
    pub ahead: Vec<Row>,
    pub undated: Vec<Row>,
}

/// One week of lectures, in which every lecture is at most once, and all that are still open.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Page {
    /// Whether a pull ever went through. Until then an empty page says nothing.
    pub ready: bool,
    pub today: NaiveDate,
    pub monday: NaiveDate,
    /// Over but still planned, oldest first. Only in the current week.
    pub overdue: Vec<Row>,
    /// Days with lectures, today first.
    pub days: Vec<Day>,
    pub open: Open,
    /// The one to write about: what ended last today, or else runs right now.
    pub selected: Option<String>,
    pub undated: usize,
    /// Lecture Logs in Notion.
    pub url: Option<String>,
    pub courses: Vec<Course>,
    pub statuses: Vec<String>,
    pub modes: Vec<String>,
}

/// The local side: everything the UI reads and writes.
pub struct Lectures {
    conn: Connection,
}

struct Stored {
    base: Log,
    patch: Patch,
    sent: Option<Patch>,
}

struct Remote {
    id: String,
    url: Option<String>,
    gone: Option<&'static str>,
    log: Log,
}

impl Lectures {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Lectures { conn: connect(path, MIGRATIONS)? })
    }

    fn write<T>(&mut self, f: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    // ---- local changes -------------------------------------------------------------

    /// Changes the given fields and queues those that differ. Returns the patch that undoes it.
    pub fn edit(&mut self, id: &str, change: &Patch) -> Result<Patch> {
        self.write(|tx| {
            let mut stored = stored(tx, id)?.ok_or(StoreError::NoSuchLecture)?;
            let before = stored.base.overlay(&stored.patch)?;
            // Refuses what would not be readable later.
            before.overlay(change)?;
            let before = before.to_patch();
            let differs = |(field, value): &(&String, &Value)| before.get(*field) != Some(*value);
            let changed: Patch = change.iter().filter(differs).map(|(f, v)| (f.clone(), v.clone())).collect();
            let undo = changed.keys().filter_map(|f| Some((f.clone(), before.get(f)?.clone()))).collect();
            if !changed.is_empty() {
                stored.patch.extend(changed);
                tx.execute(
                    "UPDATE logs SET failed = NULL, attempts = 0, not_before = 0 WHERE id = ?1",
                    [id],
                )?;
                save(tx, id, stored)?;
            }
            Ok(undo)
        })
    }

    /// Marks a lecture as held, or as planned again. Returns the new status and the undo patch.
    pub(crate) fn mark(&mut self, id: &str) -> Result<(&'static str, Patch)> {
        let log = self.log(id)?.ok_or(StoreError::NoSuchLecture)?;
        let status = if log.status.as_deref() == Some(HELD) { PLANNED } else { HELD };
        let change = Patch::from_iter([("status".to_owned(), Value::from(status))]);
        Ok((status, self.edit(id, &change)?))
    }

    /// Gives up on changes that cannot be sent.
    pub fn drop_changes(&mut self, id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE logs SET patch = '{}', sent = NULL, failed = NULL
             WHERE id = ?1 AND (failed IS NOT NULL OR hidden IS NOT NULL)",
            [id],
        )?;
        Ok(())
    }

    /// Puts refused changes back in the queue. One without a page waits until that is back.
    pub fn retry_failed(&mut self) -> Result<()> {
        self.conn.execute(
            "UPDATE logs SET failed = NULL, attempts = 0, not_before = 0 WHERE failed IS NOT NULL",
            [],
        )?;
        Ok(())
    }

    // ---- reads ---------------------------------------------------------------------

    /// A lecture as it is visible here, unless its page is gone.
    pub fn log(&self, id: &str) -> Result<Option<Log>> {
        stored(&self.conn, id)?.map(|s| s.base.overlay(&s.patch)).transpose()
    }

    /// What a lecture is called in messages.
    pub(crate) fn name(&self, id: &str) -> Result<String> {
        let log = self.log(id)?.ok_or(StoreError::NoSuchLecture)?;
        Ok(name(&log, &offerings(&self.conn)?))
    }

    /// Every lecture with a page: ID, URL and visible fields.
    fn logs(&self) -> Result<Vec<(String, Option<String>, Log)>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT id, url, base, patch FROM logs WHERE hidden IS NULL ORDER BY id")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?;
        rows.map(|row| {
            let (id, url, base, patch) = row?;
            let base: Log = serde_json::from_str(&base)?;
            Ok((id, url, base.overlay(&serde_json::from_str(&patch)?)?))
        })
        .collect()
    }

    /// The page for the week that is `week` weeks away from the current one.
    pub fn page(&self, now: DateTime<Local>, week: i32) -> Result<Page> {
        let schema: Schema = meta(&self.conn, "schema")?.unwrap_or_default();
        let ready = meta(&self.conn, "pulled")?.unwrap_or(false);
        Ok(arrange(self.logs()?, &offerings(&self.conn)?, schema, ready, now, week))
    }

    /// One for each planned lecture that begins and ends at a known hour of one day.
    pub(crate) fn reminders(&self, now: DateTime<Local>) -> Result<Vec<Reminder>> {
        let offerings = offerings(&self.conn)?;
        let reminder = |(id, _, log): (String, Option<String>, Log)| {
            let span = log.span().filter(|_| log.planned())?;
            let at = span.ends_at().filter(|at| *at > now && at.date_naive() == span.date)?;
            span.time?;
            Some(Reminder {
                id: format!("{REMINDER}{id}"),
                title: course(&log, &offerings).to_owned(),
                body: "Kuliah selesai. Tulis catatannya.".into(),
                at,
            })
        };
        Ok(self.logs()?.into_iter().filter_map(reminder).collect())
    }

    /// Lectures with changes Notion has not confirmed.
    pub fn pending(&self) -> Result<u32> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM logs WHERE patch <> '{}'", [], |r| r.get(0))?)
    }

    pub fn problems(&self) -> Result<Vec<Problem>> {
        let offerings = offerings(&self.conn)?;
        let mut stmt = self.conn.prepare(
            "SELECT id, base, patch, CASE WHEN hidden IS NULL THEN failed END FROM logs
             WHERE patch <> '{}' AND (failed IS NOT NULL OR hidden IS NOT NULL) ORDER BY id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?))
        })?;
        rows.map(|row| {
            let (id, base, patch, reason) = row?;
            let reason = reason.unwrap_or_else(|| {
                "Pertemuan ini sudah tidak ada di Notion. Perubahannya belum terkirim".into()
            });
            let changes = serde_json::from_str(&patch)?;
            Ok(Problem { id, title: name(&serde_json::from_str(&base)?, &offerings), reason, changes })
        })
        .collect()
    }

    /// Values from Notion that a change made here replaced, newest first. `task_id` is the lecture.
    pub fn conflicts(&self) -> Result<Vec<Conflict>> {
        crate::store::conflicts(&self.conn, "log_id")
    }

    // ---- used by the engine ----------------------------------------------------------

    fn next(&self, now: i64) -> Result<Option<String>> {
        let sql = "SELECT id FROM logs WHERE patch <> '{}' AND failed IS NULL AND hidden IS NULL
                     AND not_before <= ?1 ORDER BY not_before, id LIMIT 1";
        Ok(self.conn.prepare_cached(sql)?.query_row([now], |r| r.get(0)).optional()?)
    }

    fn next_due(&self) -> Result<Option<i64>> {
        let sql =
            "SELECT MIN(not_before) FROM logs WHERE patch <> '{}' AND failed IS NULL AND hidden IS NULL";
        Ok(self.conn.query_row(sql, [], |r| r.get(0))?)
    }

    /// Freezes the changes before their request leaves. Returns them with what an earlier request of
    /// unknown outcome carried, or `None` if there is nothing left to send.
    fn mark_sent(&mut self, id: &str) -> Result<Option<(Patch, Option<Patch>)>> {
        self.write(|tx| {
            let Some(Stored { patch, sent, .. }) = stored(tx, id)?.filter(|s| !s.patch.is_empty()) else {
                return Ok(None);
            };
            tx.execute("UPDATE logs SET sent = patch WHERE id = ?1", [id])?;
            Ok(Some((patch, sent)))
        })
    }

    /// Notion certainly did not apply the last request.
    fn unsend(&mut self, id: &str) -> Result<()> {
        self.write(|tx| {
            let Some(stored) = stored(tx, id)? else { return Ok(()) };
            save(tx, id, Stored { sent: None, ..stored })
        })
    }

    /// Notion refused what was sent. An edit made since then still gets its chance.
    fn fail(&mut self, id: &str, reason: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE logs SET failed = ?2 WHERE id = ?1 AND (sent IS NULL OR sent = patch)",
            params![id, reason],
        )?;
        self.unsend(id)
    }

    fn delay(&mut self, id: &str, timing: &Timing) -> Result<()> {
        let sql = "SELECT attempts FROM logs WHERE id = ?1";
        let attempts: u32 = self.conn.query_row(sql, [id], |r| r.get(0)).optional()?.unwrap_or(0);
        let wait =
            (timing.retry * 2u32.pow(attempts.min(8))).min(timing.retry_max) + jitter(timing.retry / 4);
        self.conn.execute(
            "UPDATE logs SET attempts = attempts + 1, not_before = ?2 WHERE id = ?1",
            params![id, now_ms() + wait.as_millis() as i64],
        )?;
        Ok(())
    }

    /// Notion has what was sent; `page` is the page as it is now.
    fn finish(&mut self, page: &Remote) -> Result<()> {
        self.write(|tx| {
            absorb(tx, page)?;
            if let Some(mut stored) = stored(tx, &page.id)? {
                let sent = stored.sent.take().unwrap_or_default();
                stored.patch.retain(|field, value| sent.get(field) != Some(value));
                save(tx, &page.id, stored)?;
            }
            tx.execute(
                "UPDATE logs SET pushed_at = ?2, attempts = 0, not_before = 0 WHERE id = ?1",
                params![page.id, now_ms()],
            )?;
            Ok(())
        })
    }

    /// Takes over a page that was read directly. Returns whether that was news.
    fn absorb(&mut self, page: &Remote) -> Result<bool> {
        self.write(|tx| absorb(tx, page))
    }

    fn hide(&mut self, id: &str, reason: &str) -> Result<()> {
        self.conn.execute("UPDATE logs SET hidden = ?2 WHERE id = ?1", params![id, reason])?;
        Ok(())
    }

    /// Takes over a complete pull. Returns whether anything is new, and which lectures were not in it.
    fn apply(
        &mut self,
        logs: &[Remote],
        fresh: &[Offering],
        schema: &Schema,
        grace: Duration,
    ) -> Result<(bool, Vec<String>)> {
        self.write(|tx| {
            let mut changed = false;
            let mut old: Vec<Offering> = offerings(tx)?.into_values().collect();
            let mut new = fresh.to_vec();
            old.sort_by(|a, b| a.id.cmp(&b.id));
            new.sort_by(|a, b| a.id.cmp(&b.id));
            if old != new {
                tx.execute("DELETE FROM offerings", [])?;
                for offering in fresh {
                    let json = serde_json::to_string(offering)?;
                    tx.execute(
                        "INSERT INTO offerings (id, json) VALUES (?1, ?2)",
                        params![offering.id, json],
                    )?;
                }
                changed = true;
            }
            let recent = now_ms() - grace.as_millis() as i64;
            for page in logs {
                let pushed: Option<i64> = tx
                    .prepare_cached("SELECT pushed_at FROM logs WHERE id = ?1")?
                    .query_row([&page.id], |r| r.get(0))
                    .optional()?;
                // Right after our own write the query may still answer with the old values.
                if pushed.is_none_or(|at| at <= recent) {
                    changed |= absorb(tx, page)?;
                }
            }
            if meta::<Schema>(tx, "schema")?.as_ref() != Some(schema) {
                set_meta(tx, "schema", schema)?;
                changed = true;
            }
            if meta(tx, "pulled")? != Some(true) {
                set_meta(tx, "pulled", &true)?;
                changed = true;
            }
            let seen: HashSet<&str> = logs.iter().map(|page| page.id.as_str()).collect();
            let mut stmt = tx.prepare("SELECT id FROM logs WHERE hidden IS NULL")?;
            let known =
                stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok((changed, known.into_iter().filter(|id| !seen.contains(id.as_str())).collect()))
        })
    }
}

fn stored(conn: &Connection, id: &str) -> Result<Option<Stored>> {
    let row: Option<(String, String, Option<String>)> = conn
        .prepare_cached("SELECT base, patch, sent FROM logs WHERE id = ?1 AND hidden IS NULL")?
        .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    row.map(|(base, patch, sent)| {
        Ok(Stored {
            base: serde_json::from_str(&base)?,
            patch: serde_json::from_str(&patch)?,
            sent: sent.map(|sent| serde_json::from_str(&sent)).transpose()?,
        })
    })
    .transpose()
}

/// Saves what is queued, without what `base` already says, unless a request is still on its way.
fn save(tx: &Transaction, id: &str, mut stored: Stored) -> Result<()> {
    if stored.sent.is_none() {
        let base = stored.base.to_patch();
        stored.patch.retain(|field, value| base.get(field) != Some(value));
    }
    let sent = stored.sent.map(|sent| serde_json::to_string(&sent)).transpose()?;
    tx.execute(
        "UPDATE logs SET patch = ?2, sent = ?3 WHERE id = ?1",
        params![id, serde_json::to_string(&stored.patch)?, sent],
    )?;
    Ok(())
}

/// Makes `page` the new `base`, for pushes and pulls alike, and records remote values that a queued change
/// will overwrite. If only pushes did, a pull that came first would hide them. Writes nothing without news.
fn absorb(tx: &Transaction, page: &Remote) -> Result<bool> {
    let base = serde_json::to_string(&page.log)?;
    let known: Option<bool> = tx
        .prepare_cached("SELECT hidden IS NULL AND (url, base) IS (?2, ?3) FROM logs WHERE id = ?1")?
        .query_row(params![page.id, page.url, base], |r| r.get(0))
        .optional()?;
    match known {
        Some(true) => return Ok(false),
        Some(false) => {}
        None => {
            let sql = "INSERT INTO logs (id, url, base) VALUES (?1, ?2, ?3)";
            tx.execute(sql, params![page.id, page.url, base])?;
            return Ok(true);
        }
    }
    tx.execute("UPDATE logs SET hidden = NULL WHERE id = ?1", [&page.id])?;
    let Some(old) = stored(tx, &page.id)? else { return Ok(false) };
    let (before, theirs) = (old.base.to_patch(), page.log.to_patch());
    for (field, ours) in &old.patch {
        let Some(theirs) = theirs.get(field) else { continue };
        let on_its_way = old.sent.as_ref().and_then(|sent| sent.get(field));
        if before.get(field) != Some(theirs) && ours != theirs && on_its_way != Some(theirs) {
            tx.execute(
                "INSERT INTO conflicts (log_id, title, field, kept, overwritten, at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    page.id,
                    name(&page.log, &offerings(tx)?),
                    field,
                    ours.to_string(),
                    theirs.to_string(),
                    now_ms()
                ],
            )?;
        }
    }
    tx.execute("UPDATE logs SET url = ?2, base = ?3 WHERE id = ?1", params![page.id, page.url, base])?;
    save(tx, &page.id, Stored { base: page.log.clone(), ..old })?;
    Ok(true)
}

fn offerings(conn: &Connection) -> Result<HashMap<String, Offering>> {
    let mut stmt = conn.prepare_cached("SELECT id, json FROM offerings")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    rows.map(|row| {
        let (id, json) = row?;
        let offering = Offering { id: id.clone(), ..serde_json::from_str(&json)? };
        Ok((id, offering))
    })
    .collect()
}

// ---- the page ------------------------------------------------------------------------

/// The course, or the title of the lecture itself if it belongs to none.
fn course<'a>(log: &'a Log, offerings: &'a HashMap<String, Offering>) -> &'a str {
    let course = log.offering.as_ref().and_then(|id| offerings.get(id)).map(|o| o.name.trim());
    let titles = [course.unwrap_or_default(), log.title.trim()];
    titles.into_iter().find(|title| !title.is_empty()).unwrap_or("Tanpa nama")
}

/// Course and number, as in a timetable. A lecture without a number has only its title to tell it apart.
fn place(log: &Log, offerings: &HashMap<String, Offering>) -> String {
    let title = Some(log.title.trim()).filter(|title| !title.is_empty());
    let course = course(log, offerings);
    match log.number {
        Some(number) => format!("{course} pertemuan {number}"),
        None => title.unwrap_or(course).to_owned(),
    }
}

/// The title in Notion, or where the lecture belongs if it has none.
fn name(log: &Log, offerings: &HashMap<String, Offering>) -> String {
    let title = log.title.trim();
    if title.is_empty() { place(log, offerings) } else { title.to_owned() }
}

fn arrange(
    logs: Vec<(String, Option<String>, Log)>,
    offerings: &HashMap<String, Offering>,
    schema: Schema,
    ready: bool,
    now: DateTime<Local>,
    week: i32,
) -> Page {
    let today = now.date_naive();
    let monday = today - TimeDelta::days(today.weekday().num_days_from_monday().into())
        + TimeDelta::weeks(week.into());
    let sunday = monday + Days::new(6);

    let mut held: HashMap<String, usize> = HashMap::new();
    let mut undated = 0;
    let mut open = Open::default();
    let mut shown = Vec::new();
    for (id, url, log) in logs {
        if log.status.as_deref() == Some(HELD)
            && let Some(offering) = &log.offering
        {
            *held.entry(offering.clone()).or_default() += 1;
        }
        if log.status.as_deref() == Some(ARCHIVED) {
            continue;
        }
        let (planned, span) = (log.planned(), log.span());
        let to_do = planned || log.status.as_deref() == Some(POSTPONED);
        let row = row(id, url, log, offerings);
        let Some(span) = span else {
            undated += 1;
            if to_do {
                open.undated.push(row);
            }
            continue;
        };
        let over = span.over(now);
        if to_do {
            if over { &mut open.overdue } else { &mut open.ahead }.push(row.clone());
        }
        let overdue = week == 0 && planned && over;
        if overdue || (monday..=sunday).contains(&span.date) {
            shown.push((overdue, span, row));
        }
    }
    for rows in [&mut open.overdue, &mut open.ahead] {
        rows.sort_by(|a, b| {
            (a.date, &a.time, &a.course, &a.title, &a.id).cmp(&(b.date, &b.time, &b.course, &b.title, &b.id))
        });
    }
    let number = |row: &Row| row.number.unwrap_or(f64::MAX);
    open.undated.sort_by(|a, b| {
        a.course.cmp(&b.course).then(number(a).total_cmp(&number(b))).then_with(|| a.id.cmp(&b.id))
    });
    shown.sort_by(|(_, a, x), (_, b, y)| {
        (a.date, a.time, &x.course, &x.id).cmp(&(b.date, b.time, &y.course, &y.id))
    });

    let just_ended = shown.iter().filter(|(overdue, span, _)| *overdue && span.date == today);
    let just_ended = just_ended.max_by_key(|(_, span, _)| span.ends_at());
    let running = shown.iter().rev().find(|(overdue, span, row)| {
        week == 0
            && !overdue
            && row.status == PLANNED
            && span.date == today
            && span.time.is_some_and(|t| t <= now.time())
    });
    let selected = just_ended.or(running).map(|(_, _, row)| row.id.clone());

    let (mut overdue, mut days): (Vec<Row>, Vec<Day>) = (Vec::new(), Vec::new());
    for (late, span, row) in shown {
        match days.last_mut() {
            _ if late => overdue.push(row),
            Some(day) if day.date == span.date => day.rows.push(row),
            _ => days.push(Day { date: span.date, rows: vec![row] }),
        }
    }
    days.sort_by_key(|day| (day.date != today, day.date));

    let active = offerings.values().filter(|o| o.status.as_deref() == Some(ACTIVE)).cloned();
    let mut courses: Vec<Course> =
        active.map(|offering| Course { held: *held.get(&offering.id).unwrap_or(&0), offering }).collect();
    courses
        .sort_by_key(|c| (c.offering.name.to_lowercase(), c.offering.class.clone(), c.offering.id.clone()));

    let Schema { mut statuses, modes, url } = schema;
    // It would make the lecture disappear from the page.
    statuses.retain(|status| status != ARCHIVED);
    Page { ready, today, monday, overdue, days, open, selected, undated, url, courses, statuses, modes }
}

fn row(id: String, url: Option<String>, log: Log, offerings: &HashMap<String, Offering>) -> Row {
    let clock = |time: NaiveTime| time.format("%H:%M").to_string();
    let span = log.span();
    let end_time = span.as_ref().and_then(|s| s.end?.1);
    let room = log.offering.as_ref().and_then(|id| offerings.get(id)).map(|o| o.room.clone());
    Row {
        course: course(&log, offerings).to_owned(),
        task: format!("{} ", place(&log, offerings)),
        title: log.title.trim().to_owned(),
        offering: log.offering,
        date: span.as_ref().map(|s| s.date),
        time: span.as_ref().and_then(|s| s.time).map(clock),
        end_time: end_time.map(clock),
        until: span.as_ref().and_then(Span::until),
        room: room.unwrap_or_default(),
        status: log.status.unwrap_or_else(|| PLANNED.into()),
        number: log.number,
        topic: log.topic,
        note: log.note,
        mode: log.mode,
        assignment: log.assignment,
        material: log.material,
        id,
        url,
    }
}

// ---- Notion --------------------------------------------------------------------------

/// Reads properties into a struct whose fields carry the names in `properties`. A property of another type
/// is an error: taken for an empty one, it would replace what is known.
fn read<T: DeserializeOwned>(raw: &Value, properties: &[Property]) -> Result<T, ApiError> {
    let mut fields = Patch::new();
    for (field, name, kind) in properties {
        let mut value = from_property(kind, &raw["properties"][name]).ok_or_else(|| malformed(name))?;
        if *kind == "relation" {
            value = value.get(0).cloned().unwrap_or_default();
        }
        fields.insert((*field).into(), value);
    }
    serde_json::from_value(Value::Object(fields)).map_err(|e| malformed(&e.to_string()))
}

fn to_properties(patch: &Patch) -> Value {
    let mut out = json!({});
    for (field, name, kind) in LOG {
        let Some(value) = patch.get(field) else { continue };
        let sent = match (kind, value.as_str()) {
            ("rich_text", text) => rich_text(text.unwrap_or_default()),
            ("select", Some(option)) => json!({ "name": option }),
            _ => value.clone(),
        };
        out[name] = json!({ kind: sent });
        if field == "status" {
            out[DONE] = json!({ "checkbox": *value == HELD });
        }
    }
    out
}

async fn page(api: &Client, id: &str) -> Result<Remote, ApiError> {
    parse(api, &api.send("GET", &format!("pages/{id}"), &[], None).await?)
}

fn parse(api: &Client, raw: &Value) -> Result<Remote, ApiError> {
    Ok(Remote {
        id: raw["id"].as_str().ok_or_else(|| malformed("id"))?.to_owned(),
        url: raw["url"].as_str().map(String::from),
        gone: gone(raw, &api.config.tasks),
        log: read(raw, &LOG)?,
    })
}

/// Checks every property Picu depends on, by name.
async fn schema(api: &Client) -> Result<Schema, ApiError> {
    let config = &api.config;
    let mut logs = Value::Null;
    for (source, database, properties) in [
        (&config.projects, "Course Offerings", &OFFERING[..]),
        (&config.tasks, "Lecture Logs", &[&LOG[..], &[("", DONE, "checkbox")]].concat()),
    ] {
        let raw = api.send("GET", &format!("data_sources/{source}"), &[], None).await.map_err(no_access)?;
        for (_, name, kind) in properties {
            let problem = match raw["properties"][name]["type"].as_str() {
                Some(found) if found == *kind => continue,
                Some(_) => "berubah tipe",
                None => "tidak ada",
            };
            return Err(ApiError::Fatal(format!("Property \"{name}\" {problem} di {database}")));
        }
        logs = raw;
    }
    let options = |name: &str| names(&logs["properties"][name]["select"]["options"], "name");
    let database = logs["parent"]["database_id"].as_str();
    Ok(Schema {
        statuses: options("Status"),
        modes: options("Mode"),
        url: database.map(|id| format!("https://www.notion.so/{}", id.replace('-', ""))),
    })
}

async fn rows(api: &Client, source: &str, properties: &[Property]) -> Result<Vec<Value>, ApiError> {
    let names: Vec<&str> = properties.iter().map(|(_, name, _)| *name).collect();
    let (mut all, mut cursor) = (Vec::new(), None);
    loop {
        let (rows, next) = api.query(source, &names, None, cursor.as_deref()).await?;
        all.extend(rows);
        if next.is_none() {
            return Ok(all);
        }
        cursor = next;
    }
}

/// Syncs `lectures.db` with Notion, one request at a time. Its client is its own: waiting for Notion
/// happens inside a request, and must not hold up the tasks. `tasks` in the client's configuration is the
/// Lecture Logs database, `projects` is Course Offerings.
pub struct Engine {
    store: Lectures,
    api: Client,
    timing: Timing,
    status: watch::Sender<Status>,
    /// Bumped whenever a sync changed what the UI shows.
    changes: watch::Sender<u64>,
    failures: u32,
    _lock: File,
}

/// Lectures change less often than tasks, and every pull reads all of them.
pub fn timing() -> Timing {
    let minutes = |n: u64| Duration::from_secs(n * 60);
    Timing { pull_visible: minutes(5), pull_background: minutes(15), ..Timing::default() }
}

impl Engine {
    pub fn open(path: &Path, api: Client, timing: Timing) -> Result<Self, SyncError> {
        let lock = File::create(path.with_file_name("picu.lectures.lock")).map_err(SyncError::Lock)?;
        lock.try_lock().map_err(|e| match e {
            std::fs::TryLockError::WouldBlock => SyncError::AlreadyRunning,
            std::fs::TryLockError::Error(e) => SyncError::Lock(e),
        })?;
        let mut engine = Engine {
            store: Lectures::open(path)?,
            api,
            timing,
            status: watch::Sender::new(Status::Synced),
            changes: watch::Sender::new(0),
            failures: 0,
            _lock: lock,
        };
        engine.publish(None)?;
        Ok(engine)
    }

    pub fn status(&self) -> watch::Receiver<Status> {
        self.status.subscribe()
    }

    pub fn changes(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    /// Sends every change that is due. Stops early when nothing more can get through.
    pub async fn push(&mut self) -> Result<(), SyncError> {
        while let Some(id) = self.store.next(now_ms())? {
            let result = self.push_log(&id).await;
            if let Err(SyncError::Api(error)) = &result {
                match error {
                    ApiError::Rejected(_) | ApiError::NotFound => self.store.fail(&id, &error.to_string())?,
                    ApiError::Busy | ApiError::Uncertain { .. } => self.store.delay(&id, &self.timing)?,
                    ApiError::Offline | ApiError::Throttled | ApiError::Fatal(_) => {}
                }
            }
            match result {
                Err(SyncError::Api(ApiError::Rejected(_) | ApiError::NotFound | ApiError::Busy)) => {}
                other => other?,
            }
            self.publish(None)?;
            self.changed();
        }
        Ok(())
    }

    async fn push_log(&mut self, id: &str) -> Result<(), SyncError> {
        // Reading first shows what is about to be overwritten, and whether a lost request landed.
        // shortcut: an edit in Notion between this read and the write goes unlogged; the API has no If-Match.
        let page = match page(&self.api, id).await {
            Err(ApiError::NotFound) => return Ok(self.store.hide(id, "inaccessible")?),
            page => page?,
        };
        if let Some(reason) = page.gone {
            return Ok(self.store.hide(id, reason)?);
        }
        self.store.absorb(&page)?;
        let Some((patch, earlier)) = self.store.mark_sent(id)? else { return Ok(()) };
        // An earlier request of unknown outcome may still land, so other values are written over it.
        let current = page.log.to_patch();
        let there = patch.iter().all(|(field, value)| current.get(field) == Some(value));
        if there && earlier.is_none_or(|earlier| earlier == patch) {
            return Ok(self.store.finish(&page)?);
        }
        match self.update(id, &patch).await {
            Ok(page) => Ok(self.store.finish(&page)?),
            Err(error) => {
                // Only `fail` may compare with what was sent, and it takes care of the rest itself.
                if !matches!(error, ApiError::Uncertain { .. } | ApiError::Rejected(_) | ApiError::NotFound) {
                    self.store.unsend(id)?;
                }
                Err(error.into())
            }
        }
    }

    async fn update(&mut self, id: &str, patch: &Patch) -> Result<Remote, ApiError> {
        let cached = meta::<Schema>(&self.store.conn, "schema").ok().flatten();
        if cached.is_none_or(|schema| !schema.unknown(patch).is_empty()) {
            let unknown = schema(&self.api).await?.unknown(patch);
            if !unknown.is_empty() {
                return Err(ApiError::Rejected(format!("opsi tidak ada di Notion: {}", unknown.join(", "))));
            }
        }
        let body = json!({ "properties": to_properties(patch) });
        let raw = self.api.send("PATCH", &format!("pages/{id}"), &[], Some(&body)).await?;
        parse(&self.api, &raw)
    }

    /// Reads everything. A lecture is hidden only after its own page confirms that it is gone.
    pub async fn pull(&mut self) -> Result<(), SyncError> {
        let schema = schema(&self.api).await?;
        let config = &self.api.config;
        let mut offerings = Vec::new();
        for raw in rows(&self.api, &config.projects, &OFFERING).await? {
            let id = raw["id"].as_str().ok_or_else(|| malformed("id"))?.to_owned();
            offerings.push(Offering { id, ..read(&raw, &OFFERING)? });
        }
        let logs = rows(&self.api, &config.tasks, &LOG).await?;
        let logs = logs.iter().map(|raw| parse(&self.api, raw)).collect::<Result<Vec<_>, _>>()?;
        let (changed, missing) = self.store.apply(&logs, &offerings, &schema, self.timing.grace)?;
        if changed {
            self.changed();
        }
        for id in missing {
            let gone = match page(&self.api, &id).await {
                Ok(page) if page.gone.is_none() => {
                    if self.store.absorb(&page)? {
                        self.changed();
                    }
                    continue;
                }
                Ok(page) => page.gone.unwrap_or_default(),
                Err(ApiError::NotFound) => "inaccessible",
                Err(error) => return Err(error.into()),
            };
            self.store.hide(&id, gone)?;
            self.changed();
        }
        self.publish(None)
    }

    /// Runs until every signal sender is gone.
    pub async fn run(mut self, signals: &mut mpsc::UnboundedReceiver<Signal>) {
        let mut last_pull: Option<Instant> = None;
        let mut visible = true;
        let mut trouble: Option<SyncError> = None;
        let halts = |trouble: &Option<SyncError>| matches!(trouble, Some(SyncError::Api(ApiError::Fatal(_))));
        loop {
            let interval = if visible { self.timing.pull_visible } else { self.timing.pull_background };
            if !halts(&trouble) {
                let _ = self.publish(trouble.as_ref());
                let result = async {
                    let pushed = self.push().await;
                    // One lecture that cannot be read must not hide why: only a pull names the property.
                    let reachable =
                        matches!(pushed, Ok(()) | Err(SyncError::Api(ApiError::Uncertain { .. })));
                    if reachable && last_pull.is_none_or(|at| at.elapsed() >= interval) {
                        self.pull().await?;
                        last_pull = Some(Instant::now());
                    }
                    pushed
                }
                .await;
                trouble = result.err();
                self.failures = if trouble.is_some() { self.failures + 1 } else { 0 };
                let _ = self.publish(trouble.as_ref());
            }

            let wait = if trouble.is_some() {
                let retry = (self.timing.retry * 2u32.pow(self.failures.min(8))).min(self.timing.retry_max);
                retry + jitter(self.timing.retry / 4)
            } else {
                let pull = interval.saturating_sub(last_pull.map_or(interval, |at| at.elapsed()));
                let queued = self.store.next_due().ok().flatten();
                queued.map_or(pull, |at| pull.min(Duration::from_millis((at - now_ms()).max(0) as u64)))
            };
            tokio::select! {
                signal = signals.recv() => match signal {
                    None => return,
                    Some(Signal::Changed) => {}
                    Some(Signal::Focused) => last_pull = last_pull.filter(|at| at.elapsed() < FOCUS),
                    Some(Signal::Visible(now)) => visible = now,
                    Some(Signal::Retry) => {
                        last_pull = None;
                        trouble = self.store.retry_failed().err().map(SyncError::Store);
                    }
                },
                () = tokio::time::sleep(wait), if !halts(&trouble) => {}
            }
        }
    }

    fn changed(&self) {
        self.changes.send_modify(|n| *n += 1);
    }

    fn publish(&mut self, trouble: Option<&SyncError>) -> Result<(), SyncError> {
        let count = self.store.pending()?;
        let problems = self.store.problems()?;
        let status = match (trouble, problems.first()) {
            (Some(SyncError::Api(ApiError::Offline)), _) => Status::Offline { count },
            (Some(error @ (SyncError::Api(ApiError::Fatal(_)) | SyncError::Store(_))), _) => {
                Status::Failed { count, reason: error.to_string() }
            }
            (_, Some(problem)) => {
                Status::Failed { count, reason: format!("{}: {}", problem.title, problem.reason) }
            }
            // A hiccup is not worth alarming anyone about, a lasting one is.
            (Some(error), _) if self.failures >= 3 => Status::Failed { count, reason: error.to_string() },
            _ if count > 0 => Status::Pending { count },
            _ => Status::Synced,
        };
        self.status.send_if_modified(|current| {
            let changed = *current != status;
            *current = status;
            changed
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(at: &str) -> DateTime<Local> {
        at.parse::<chrono::NaiveDateTime>().unwrap().and_local_timezone(Local).unwrap()
    }

    /// `2026-12-28` stays a day, `2026-12-28T09:00:00` becomes an instant like those of Notion.
    fn log(id: &str, start: &str, end: &str, status: &str) -> (String, Option<String>, Log) {
        let value = |at: &str| if at.contains('T') { local(at).to_rfc3339() } else { at.to_owned() };
        let end = Some(value(end)).filter(|end| !end.is_empty());
        let log = Log {
            date: (!start.is_empty()).then(|| Due::new(&value(start), end.as_deref())),
            status: Some(status.to_owned()).filter(|s| !s.is_empty()),
            offering: Some("mk".into()),
            ..Log::default()
        };
        (id.to_owned(), None, log)
    }

    /// Overdue ones, then each day with its lectures.
    fn page(logs: &[(String, Option<String>, Log)], now: &str, week: i32) -> (String, Vec<String>, Page) {
        let schema = Schema { statuses: vec![PLANNED.into(), ARCHIVED.into()], ..Schema::default() };
        let offering = Offering {
            id: "mk".into(),
            name: "Contoh".into(),
            status: Some(ACTIVE.into()),
            ..Offering::default()
        };
        let page =
            arrange(logs.to_vec(), &[("mk".to_owned(), offering)].into(), schema, true, local(now), week);
        let ids = |rows: &[Row]| rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>().join(" ");
        let days = page.days.iter().map(|d| format!("{} {}", d.date.format("%d/%m"), ids(&d.rows))).collect();
        (ids(&page.overdue), days, page)
    }

    #[test]
    fn a_week_shows_every_lecture_once() {
        // 2026-12-30 is a Wednesday.
        let logs = [
            log("lama", "2026-11-02T09:00:00", "2026-11-02T11:00:00", PLANNED),
            log("senin", "2026-12-28T09:00:00", "2026-12-28T11:00:00", HELD),
            log("pagi", "2026-12-30T08:00:00", "2026-12-30T10:00:00", ""),
            log("siang", "2026-12-30T13:00:00", "2026-12-30T15:00:00", PLANNED),
            log("jumat", "2027-01-01T09:00:00", "2027-01-01T11:00:00", PLANNED),
            log("arsip", "2026-12-30T08:00:00", "2026-12-30T10:00:00", ARCHIVED),
            log("libur", "2026-12-29", "", "Libur"),
        ];
        let (overdue, days, all) = page(&logs, "2026-12-30T10:30:00", 0);
        assert_eq!(overdue, "lama pagi");
        assert_eq!(days, ["30/12 siang", "28/12 senin", "29/12 libur", "01/01 jumat"]);
        // Not the oldest one: the lecture that was just given.
        assert_eq!(all.selected.as_deref(), Some("pagi"));
        assert_eq!((all.courses.len(), all.courses[0].held, all.statuses), (1, 1, vec![PLANNED.to_owned()]));

        // Another week shows all of its own, and nothing that is overdue apart.
        let (overdue, days, all) = page(&logs, "2026-12-30T10:30:00", -8);
        assert_eq!((overdue.as_str(), days, all.selected), ("", vec!["02/11 lama".to_owned()], None));

        // During a lecture that one is selected, unless one from today still lacks its note.
        assert_eq!(page(&logs[3..], "2026-12-30T14:00:00", 0).2.selected.as_deref(), Some("siang"));
        assert_eq!(page(&logs, "2026-12-30T14:00:00", 0).2.selected.as_deref(), Some("pagi"));
        assert_eq!(page(&logs[4..], "2026-12-30T14:00:00", 0).2.selected, None);
    }

    #[test]
    fn a_lecture_is_over_when_its_known_end_is() {
        for (start, end, last_moment, over) in [
            ("2026-12-28T09:00:00", "2026-12-28T11:00:00", "2026-12-28T10:59:00", "2026-12-28T11:00:00"),
            // No end, no hour, a range of days: until the last day has passed.
            ("2026-12-28T09:00:00", "", "2026-12-28T23:59:00", "2026-12-29T00:00:00"),
            ("2026-12-28", "", "2026-12-28T23:59:00", "2026-12-29T00:00:00"),
            ("2026-12-28", "2027-01-01", "2027-01-01T23:59:00", "2027-01-02T00:00:00"),
            // Until midnight, and beginning at midnight.
            ("2026-12-31T22:00:00", "2027-01-01T00:00:00", "2026-12-31T23:59:00", "2027-01-01T00:00:00"),
            ("2026-12-29T00:00:00", "2026-12-29T00:30:00", "2026-12-29T00:29:00", "2026-12-29T00:30:00"),
        ] {
            let logs = [log("a", start, end, PLANNED)];
            assert_eq!(page(&logs, last_moment, 0).0, "", "{start} {end}");
            assert_eq!(page(&logs, over, 0).0, "a", "{start} {end}");
        }
    }

    #[test]
    fn days_weeks_and_years_change_at_local_midnight() {
        let logs = [
            log("minggu", "2027-01-03T23:30:00", "2027-01-04T00:00:00", HELD),
            log("senin", "2027-01-04T00:00:00", "2027-01-04T01:00:00", HELD),
            log("tutup-tahun", "2026-12-31T23:00:00", "2027-01-01T01:00:00", HELD),
            log("tahun-baru", "2027-01-01T00:00:00", "2027-01-01T01:00:00", HELD),
        ];
        let week = ["31/12 tutup-tahun", "01/01 tahun-baru", "03/01 minggu"];
        assert_eq!(page(&logs, "2026-12-28T00:00:00", 0).1, week);
        assert_eq!(
            page(&logs, "2027-01-03T23:59:59", 0).1,
            ["03/01 minggu", "31/12 tutup-tahun", "01/01 tahun-baru"]
        );
        assert_eq!(page(&logs, "2027-01-04T00:00:00", 0).1, ["04/01 senin"]);
        assert_eq!(page(&logs, "2027-01-04T00:00:00", -1).1, week);
        assert_eq!(page(&logs, "2026-12-27T23:59:59", 1).1, week);
        let (_, _, all) = page(&logs, "2027-01-03T12:00:00", 0);
        let row = &all.days[0].rows[0];
        // Midnight is no second day.
        assert_eq!((row.until, row.end_time.as_deref()), (None, Some("00:00")));
        assert_eq!(all.days[1].rows[0].until, "2027-01-01".parse().ok());
    }

    #[test]
    fn ranges_and_missing_dates_are_shown_as_they_are() {
        let logs = [
            log("rentang", "2026-12-28", "2027-01-01", PLANNED),
            log("berjam", "2026-12-29T08:00:00", "2026-12-31T17:00:00", PLANNED),
            log("hari", "2026-12-29", "", PLANNED),
            log("terbalik", "2026-12-29T09:00:00", "2026-12-29T08:00:00", PLANNED),
            log("kosong", "", "", PLANNED),
            log("arsip", "", "", ARCHIVED),
        ];
        let (overdue, days, all) = page(&logs, "2026-12-30T12:00:00", 0);
        // The one without an hour comes first. An end before the start counts for nothing.
        assert_eq!(
            (overdue.as_str(), days),
            ("hari terbalik", vec!["28/12 rentang".to_owned(), "29/12 berjam".into()])
        );
        assert_eq!((all.undated, all.days[0].rows[0].until), (1, "2027-01-01".parse().ok()));
        let row = &all.days[1].rows[0];
        let times = (row.time.as_deref(), row.end_time.as_deref(), row.until);
        assert_eq!(times, (Some("08:00"), Some("17:00"), "2026-12-31".parse().ok()));
        // Shown on its first day only.
        assert_eq!(page(&logs, "2027-01-04T12:00:00", 0).1, Vec::<String>::new());
    }

    #[test]
    fn every_lecture_still_to_be_held_is_listed_whatever_its_week() {
        let numbered = |id: &str, number: Option<f64>| {
            let (id, url, log) = log(id, "", "", "");
            (id, url, Log { number, ..log })
        };
        let logs = [
            log("jauh", "2027-03-01T09:00:00", "2027-03-01T11:00:00", PLANNED),
            log("siang", "2026-12-30T13:00:00", "2026-12-30T15:00:00", ""),
            log("hari", "2026-12-30", "", PLANNED),
            log("lama", "2026-08-18", "2026-08-22", PLANNED),
            log("tunda", "2026-09-01", "", POSTPONED),
            log("sudah", "2026-08-25", "", HELD),
            log("libur", "2026-08-17", "", "Libur"),
            log("arsip", "2026-08-17", "", ARCHIVED),
            log("sudah-tanpa-tanggal", "", "", HELD),
            numbered("tanpa-nomor", None),
            numbered("ke-10", Some(10.0)),
            numbered("ke-2", Some(2.0)),
        ];
        let ids = |rows: &[Row]| rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>().join(" ");
        // The list does not depend on the week that is open.
        for week in [0, -8] {
            let (_, _, all) = page(&logs, "2026-12-30T10:00:00", week);
            assert_eq!(ids(&all.open.overdue), "lama tunda");
            assert_eq!(ids(&all.open.ahead), "hari siang jauh");
            assert_eq!(ids(&all.open.undated), "ke-2 ke-10 tanpa-nomor");
            assert_eq!(all.undated, 4);
        }
        // Over at the same moment as on the page of the week.
        let (overdue, _, all) = page(&logs, "2026-12-30T15:00:00", 0);
        assert_eq!((overdue.as_str(), ids(&all.open.overdue).as_str()), ("lama siang", "lama tunda siang"));
    }

    #[test]
    fn a_lecture_goes_by_its_title_in_notion() {
        let offering = Offering { id: "mk".into(), name: "Contoh".into(), ..Offering::default() };
        let offerings = [("mk".to_owned(), offering)].into();
        for (title, number, shown, task) in [
            ("Input nilai", None, "Input nilai", "Input nilai "),
            ("Kuis satu", Some(3.0), "Kuis satu", "Contoh pertemuan 3 "),
            (" ", Some(3.0), "Contoh pertemuan 3", "Contoh pertemuan 3 "),
            ("", None, "Contoh", "Contoh "),
        ] {
            let log = Log { title: title.into(), number, offering: Some("mk".into()), ..Log::default() };
            assert_eq!(name(&log, &offerings), shown);
            let row = row("a".into(), None, log, &offerings);
            assert_eq!(
                (row.title.as_str(), row.course.as_str(), row.task.as_str()),
                (title.trim(), "Contoh", task)
            );
        }
    }

    #[test]
    fn done_goes_out_with_the_status_only() {
        let patch = |value: Value| value.as_object().unwrap().clone();
        for (status, done) in [(json!(HELD), true), (json!("Libur"), false), (Value::Null, false)] {
            let sent = to_properties(&patch(json!({ "status": status })));
            assert_eq!(sent[DONE], json!({ "checkbox": done }));
        }
        let sent = to_properties(&patch(json!({ "note": "", "mode": null, "assignment": true })));
        let expected = json!({
            "Catatan Singkat": { "rich_text": [] }, "Mode": { "select": null }, "Ada Tugas": { "checkbox": true },
        });
        assert_eq!(sent, expected);
    }
}
