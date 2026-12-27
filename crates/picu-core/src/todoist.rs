//! Mirrors the Today view to one Todoist project and takes a single thing back: ticked boxes.
//!
//! There is no queue. Every round compares Today with what Todoist last accepted (`sent`), and the
//! difference becomes commands. A command is saved with its UUID before it leaves and is repeated
//! word for word until its outcome is known, because Todoist skips a UUID it has already carried out.
//! Only items in the `todoist` table are ever named in a command.
//!
//! The order of a round matters. Creates of unknown outcome go first: a tick on an item we do not know
//! yet would be read once and lost. Then comes the pull, and only then anything that could hide a tick.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, Local, NaiveDate, SecondsFormat, Utc};
use rusqlite::{Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;
use uuid::Uuid;

use crate::model::Task;
use crate::notion::jitter;
use crate::store::{Store, StoreError, View, complete, now_ms, set_meta};
use crate::sync::{Signal, Status};

const DAY: i64 = 24 * 3600 * 1000;
/// Todoist forgets the UUID of a finished command after 14 days at the earliest.
const UUID_LIFE: i64 = 13 * DAY;
const MAX_COMMANDS: usize = 100;
/// Form encoding can triple the size, and Todoist accepts 1 MiB.
const MAX_BYTES: usize = 300_000;
/// Todoist cuts longer texts without saying so.
const MAX_TITLE: usize = 2048;
const MAX_NOTE: usize = 16_383;
const META: &str = "todoist";

#[derive(Debug, thiserror::Error)]
pub enum MirrorError {
    #[error(transparent)]
    Store(#[from] StoreError),
    /// No connection was made.
    #[error("Tidak ada koneksi ke Todoist")]
    Offline,
    #[error("Todoist sedang membatasi permintaan")]
    Throttled(Option<Duration>),
    /// The request may or may not have been applied.
    #[error("Jawaban Todoist tidak pasti: {0}")]
    Uncertain(String),
    #[error("Todoist menolak permintaan: {0}")]
    Refused(String),
    /// Nothing can work until the user fixes something.
    #[error("{0}")]
    Fatal(String),
    #[error("Sinkronisasi Todoist sudah berjalan di proses lain")]
    AlreadyRunning,
    #[error("Berkas kunci Todoist tidak bisa dibuka: {0}")]
    Lock(std::io::Error),
}

type Result<T> = std::result::Result<T, MirrorError>;

#[derive(Clone)]
pub struct MirrorConfig {
    pub base_url: String,
    pub token: String,
    /// Name of the Todoist project that belongs to Picu.
    pub project: String,
    /// Longer than the 15 seconds Todoist itself allows a request.
    pub timeout: Duration,
    /// Time between rounds. Each one looks at the date again, so this also bounds how late a new day is seen.
    pub poll: Duration,
    /// How soon to look again while a deleted item may still turn out to have been ticked.
    pub recheck: Duration,
    /// Lets a burst of edits become one request.
    pub debounce: Duration,
    pub retry: Duration,
    pub retry_max: Duration,
}

impl MirrorConfig {
    pub fn new(token: String, project: String) -> Self {
        let secs = Duration::from_secs;
        MirrorConfig {
            base_url: "https://api.todoist.com/api/v1".into(),
            token,
            project,
            timeout: secs(30),
            poll: secs(60),
            recheck: secs(20),
            debounce: secs(2),
            retry: secs(2),
            retry_max: secs(5 * 60),
        }
    }
}

/// What is known about the project and the account, kept in `meta`.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Link {
    /// The configured name that `project` was found by.
    name: String,
    project: Option<String>,
    /// The project was deleted or archived in Todoist. Only the user can decide to go on.
    lost: Option<String>,
    /// A `project_add` of unknown outcome, and when it was saved.
    create: Option<(Value, i64)>,
    sync_token: Option<String>,
}

/// One task and its item. `item_id` is empty before Todoist confirmed the item, and after it was deleted there.
struct Row {
    task_id: String,
    item_id: Option<String>,
    /// Content Todoist last accepted.
    sent: Option<Value>,
    /// Frozen with its UUID. With `failed` set, Todoist refused it.
    command: Option<Value>,
    command_at: i64,
    failed: Option<String>,
    /// We deleted the item, and the activity log has not confirmed yet that nobody ticked it before.
    removed_at: Option<i64>,
    /// The item was deleted in Todoist on this day.
    deleted_on: Option<String>,
}

impl Row {
    fn runs(&self, kind: &str) -> bool {
        self.failed.is_none() && self.command.as_ref().is_some_and(|c| c["type"] == kind)
    }

    fn pending(&self) -> bool {
        self.failed.is_none() && self.command.is_some()
    }
}

#[derive(Debug, PartialEq)]
enum Action {
    /// Freeze and send this command. The item, if there is one yet, is in `args.id`.
    Send(&'static str, Value),
    /// The refused command is no longer needed.
    Settle,
    Forget,
}

#[derive(Clone, Copy, PartialEq)]
enum Fate {
    Done,
    Deleted,
}

enum Verdict {
    Done(Option<String>),
    Refused { tag: String, message: String },
    Unknown(MirrorError),
}

pub struct Mirror {
    store: Store,
    http: reqwest::Client,
    config: MirrorConfig,
    status: watch::Sender<Status>,
    /// Bumped whenever a task was completed from Todoist.
    changes: watch::Sender<u64>,
    failures: u32,
    /// A round went through, so the status is more than a guess.
    synced_once: bool,
    /// The user asked to go on after the project was lost.
    relink: bool,
    /// Held for the mirror's lifetime: two of them could give one task two items.
    _lock: File,
}

impl Mirror {
    pub fn open(path: &Path, config: MirrorConfig) -> Result<Self> {
        let lock = File::create(path.with_extension("todoist.lock")).map_err(MirrorError::Lock)?;
        lock.try_lock().map_err(|e| match e {
            std::fs::TryLockError::WouldBlock => MirrorError::AlreadyRunning,
            std::fs::TryLockError::Error(e) => MirrorError::Lock(e),
        })?;
        let http = reqwest::Client::builder()
            .timeout(config.timeout)
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| MirrorError::Fatal(e.to_string()))?;
        let mut mirror = Mirror {
            store: Store::open(path)?,
            http,
            config,
            status: watch::Sender::new(Status::Synced),
            changes: watch::Sender::new(0),
            failures: 0,
            synced_once: false,
            relink: false,
            _lock: lock,
        };
        mirror.publish(None)?;
        Ok(mirror)
    }

    pub fn status(&self) -> watch::Receiver<Status> {
        self.status.subscribe()
    }

    pub fn changes(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    /// Tries refused commands again, and looks for the project again if it was lost.
    pub fn retry(&mut self) -> Result<()> {
        self.relink = true;
        self.store.conn.execute("UPDATE todoist SET failed = NULL", []).map_err(StoreError::from)?;
        Ok(())
    }

    /// Brings both sides together once, for the Today view of `today`.
    pub async fn round(&mut self, today: NaiveDate) -> Result<()> {
        let project = self.project().await?;
        self.renew_old_commands(&project).await?;
        self.send_commands(true, today).await?;
        self.pull(&project, today).await?;
        self.check_removed().await?;
        self.prepare(&project, today).await?;
        self.send_commands(false, today).await?;
        self.synced_once = true;
        Ok(())
    }

    // ---- project ---------------------------------------------------------------------

    fn link(&self) -> Result<Link> {
        Ok(self.store.meta(META)?.unwrap_or_default())
    }

    /// The ID of our project: the one found before, one with the configured name, or a new one.
    async fn project(&mut self) -> Result<String> {
        let mut link = self.link()?;
        if link.lost.is_none() {
            self.relink = false;
        } else if !self.relink {
            return Err(self.lost());
        }
        if let (Some(id), true) = (&link.project, link.name == self.config.project) {
            return Ok(id.clone());
        }
        let body = self.sync(&[("sync_token", "*"), ("resource_types", r#"["projects"]"#)]).await?;
        let named = |p: &&Value| {
            p["name"] == self.config.project.as_str() && p["is_deleted"] != true && p["is_archived"] != true
        };
        let found: Vec<&str> =
            list(&body, "projects")?.iter().filter(named).filter_map(|p| p["id"].as_str()).collect();
        let id = match found.as_slice() {
            [id] => (*id).to_owned(),
            [] => self.create_project(&mut link).await?,
            _ => {
                let name = &self.config.project;
                return Err(MirrorError::Fatal(format!("Ada beberapa project \"{name}\" di Todoist")));
            }
        };
        let replaced = link.lost.take().is_some_and(|old| old != id);
        (link.name, link.project, link.create) = (self.config.project.clone(), Some(id.clone()), None);
        self.store.write(|tx| {
            if replaced {
                // Their items went away with the old project.
                tx.execute("DELETE FROM todoist", [])?;
            }
            set_meta(tx, META, &link)
        })?;
        self.relink = false;
        Ok(id)
    }

    async fn create_project(&mut self, link: &mut Link) -> Result<String> {
        let fresh = |at: i64| now_ms() - at < UUID_LIFE;
        let command = match link.create.take() {
            Some((command, at)) if fresh(at) && command["args"]["name"] == self.config.project.as_str() => {
                link.create = Some((command.clone(), at));
                command
            }
            _ => {
                let command = command("project_add", json!({ "name": self.config.project }));
                link.create = Some((command.clone(), now_ms()));
                self.store.set_meta(META, link)?;
                command
            }
        };
        let body = self.sync(&[("commands", &json!([command]).to_string())]).await?;
        match verdict(&body, &command) {
            Verdict::Done(Some(id)) => Ok(id),
            Verdict::Done(None) => Err(malformed("temp_id_mapping")),
            Verdict::Unknown(error) => Err(error),
            Verdict::Refused { message, .. } => {
                link.create = None;
                self.store.set_meta(META, link)?;
                let name = &self.config.project;
                Err(MirrorError::Fatal(format!("Todoist menolak membuat project \"{name}\": {message}")))
            }
        }
    }

    fn lost(&self) -> MirrorError {
        let name = &self.config.project;
        MirrorError::Fatal(format!(
            "Project \"{name}\" dihapus atau diarsipkan di Todoist. Coba lagi untuk membuatnya kembali"
        ))
    }

    // ---- Todoist to Picu -------------------------------------------------------------

    async fn pull(&mut self, project: &str, today: NaiveDate) -> Result<()> {
        let since = self.link()?.sync_token;
        let since = since.as_deref().unwrap_or("*");
        let body = self.sync(&[("sync_token", since), ("resource_types", r#"["items","projects"]"#)]).await?;
        let sync_token = body["sync_token"].as_str().ok_or_else(|| malformed("sync_token"))?.to_owned();
        let (items, projects) = (list(&body, "items")?, list(&body, "projects")?);
        let full = body["full_sync"] == true;

        let mut fates: HashMap<String, Option<Fate>> = HashMap::new();
        for item in items {
            fates.insert(item["id"].as_str().ok_or_else(|| malformed("items"))?.to_owned(), fate(item));
        }
        if full {
            // A full sync leaves out what is finished as well as what is deleted.
            let rows = self.rows()?;
            for id in rows.iter().filter(|r| r.removed_at.is_none()).filter_map(|r| r.item_id.as_ref()) {
                if !fates.contains_key(id) {
                    let item = self.get(&format!("tasks/{id}"), &[]).await?;
                    fates.insert(id.clone(), item.map_or(Some(Fate::Deleted), |item| fate(&item)));
                }
            }
        }
        let closed = |p: &Value| p["is_deleted"] == true || p["is_archived"] == true;
        let lost = match projects.iter().find(|p| p["id"] == project) {
            Some(ours) => closed(ours),
            // A full sync may lag behind, so a missing project has to be confirmed.
            None if full => self.get(&format!("projects/{project}"), &[]).await?.is_none_or(|p| closed(&p)),
            None => false,
        };

        let rows = self.rows()?;
        let mut link = self.link()?;
        link.sync_token = Some(sync_token);
        if lost {
            link.lost = link.project.take();
        }
        let ticked = self.store.write(|tx| {
            let mut ticked = false;
            for row in rows.iter().filter(|r| r.removed_at.is_none()) {
                let Some(fate) = row.item_id.as_ref().and_then(|id| *fates.get(id)?) else { continue };
                match fate {
                    // Our own command, whose answer got lost. The task may be open again by now.
                    Fate::Done if row.runs("item_complete") => forget(tx, &row.task_id)?,
                    Fate::Done => {
                        complete(tx, &row.task_id)?;
                        forget(tx, &row.task_id)?;
                        ticked = true;
                    }
                    Fate::Deleted if row.runs("item_delete") => removed(tx, &row.task_id)?,
                    Fate::Deleted => deleted_there(tx, &row.task_id, today)?,
                }
            }
            set_meta(tx, META, &link)?;
            Ok(ticked)
        })?;
        if ticked {
            self.changed();
        }
        if lost { Err(self.lost()) } else { Ok(()) }
    }

    /// An item loses its tick when it is deleted, so one that was ticked between our last pull and our
    /// delete shows only in the activity log. That lags by up to half a minute, and once it knows about the
    /// delete it knows about everything before.
    async fn check_removed(&mut self) -> Result<()> {
        for row in self.rows()? {
            let (Some(at), Some(item)) = (row.removed_at, &row.item_id) else { continue };
            let query = [("object_type", "item"), ("object_id", item), ("limit", "100")];
            let events = match self.get("activities", &query).await {
                Ok(Some(body)) => list(&body, "results")?.clone(),
                // Without the log there is no evidence, and that must not stop everything else.
                Ok(None) | Err(MirrorError::Refused(_)) => Vec::new(),
                Err(error) => return Err(error),
            };
            let known = events.iter().any(|e| e["event_type"] == "deleted");
            if !known && now_ms() - at < DAY {
                continue;
            }
            let ticks =
                events.iter().filter(|e| e["event_type"] == "completed" || e["event_type"] == "uncompleted");
            let last = ticks.max_by_key(|e| e["event_date"].as_str().unwrap_or_default().to_owned());
            let ticked = last.is_some_and(|e| e["event_type"] == "completed");
            self.store.write(|tx| {
                if ticked {
                    complete(tx, &row.task_id)?;
                }
                forget(tx, &row.task_id)
            })?;
            if ticked {
                self.changed();
            }
        }
        Ok(())
    }

    // ---- Picu to Todoist -------------------------------------------------------------

    /// Freezes the commands that turn what Todoist has into what Today shows.
    async fn prepare(&mut self, project: &str, today: NaiveDate) -> Result<()> {
        for (task_id, action) in self.plan(project, today)? {
            let refusal = match &action {
                Action::Send(kind @ ("item_complete" | "item_delete"), args) => {
                    self.has_subtasks(args["id"].as_str().unwrap_or_default(), kind).await?
                }
                _ => false,
            };
            self.store.write(|tx| match action {
                Action::Forget => forget(tx, &task_id),
                Action::Settle => {
                    let sql = "UPDATE todoist SET failed = NULL, command = NULL WHERE task_id = ?1";
                    Ok(tx.execute(sql, [&task_id]).map(drop)?)
                }
                // Todoist would close or delete them too, and they are not ours. Checked again next round.
                Action::Send(..) if refusal => {
                    let reason = "itemnya punya subtugas di Todoist, jadi dibiarkan di sana";
                    let sql = "UPDATE todoist SET failed = ?2, command = NULL WHERE task_id = ?1";
                    Ok(tx.execute(sql, [&task_id, reason]).map(drop)?)
                }
                Action::Send(kind, args) => freeze(tx, &task_id, &command(kind, args)),
            })?;
        }
        Ok(())
    }

    fn plan(&self, project: &str, today: NaiveDate) -> Result<Vec<(String, Action)>> {
        let mut rows: HashMap<String, Row> =
            self.rows()?.into_iter().map(|row| (row.task_id.clone(), row)).collect();
        let mut plan = Vec::new();
        for task in self.store.view(&View::Today, today)? {
            let row = rows.remove(&task.id);
            if let Some(action) = wanted(&task, row.as_ref(), project, today) {
                plan.push((task.id, action));
            }
        }
        for (task_id, row) in rows {
            let closed = self.store.task(&task_id)?.is_some_and(|task| task.complete);
            if let Some(action) = unwanted(&row, closed, today) {
                plan.push((task_id, action));
            }
        }
        Ok(plan)
    }

    async fn has_subtasks(&self, item: &str, kind: &str) -> Result<bool> {
        let query = [("parent_id", item), ("limit", "1")];
        if let Some(body) = self.get("tasks", &query).await?
            && !list(&body, "results")?.is_empty()
        {
            return Ok(true);
        }
        if kind == "item_complete" {
            return Ok(false);
        }
        // Finished subtasks are deleted along with the item as well.
        // shortcut: sees the last 88 days only, the longest range Todoist answers is 3 months.
        let (since, until) = (utc(now_ms() - 88 * DAY), utc(now_ms() + DAY));
        let query = [("parent_id", item), ("limit", "1"), ("since", &since), ("until", &until)];
        let body = self.get("tasks/completed/by_completion_date", &query).await?;
        Ok(match body {
            Some(body) => !list(&body, "items")?.is_empty(),
            None => false,
        })
    }

    /// Sends every frozen command, or only the creates.
    async fn send_commands(&mut self, creates_only: bool, today: NaiveDate) -> Result<()> {
        let mut rows = self.rows()?;
        rows.retain(|row| row.pending() && (!creates_only || row.item_id.is_none()));
        let mut rest = rows.as_slice();
        while !rest.is_empty() {
            let mut bytes = 0;
            let fits = |row: &&Row| {
                bytes += row.command.as_ref().map_or(0, |c| c.to_string().len());
                bytes <= MAX_BYTES
            };
            let size = rest.iter().take(MAX_COMMANDS).take_while(fits).count().max(1);
            let (batch, later) = rest.split_at(size);
            self.publish(None)?;
            let commands: Vec<&Value> = batch.iter().filter_map(|row| row.command.as_ref()).collect();
            let body = self.sync(&[("commands", &json!(commands).to_string())]).await?;
            let mut trouble = None;
            let mut link = self.link()?;
            let mut lost = false;
            self.store.write(|tx| {
                for (row, command) in batch.iter().zip(&commands) {
                    match verdict(&body, command) {
                        Verdict::Done(id) => accepted(tx, row, command, id)?,
                        Verdict::Unknown(error) => trouble = Some(error),
                        Verdict::Refused { tag, .. } if tag == "PROJECT_NOT_FOUND" => lost = true,
                        Verdict::Refused { tag, .. } if tag == "ITEM_NOT_FOUND" => {
                            deleted_there(tx, &row.task_id, today)?;
                        }
                        Verdict::Refused { message, .. } => {
                            let sql = "UPDATE todoist SET failed = ?2 WHERE task_id = ?1";
                            tx.execute(sql, [&row.task_id, &message])?;
                        }
                    }
                }
                if lost {
                    link.lost = link.project.take();
                    set_meta(tx, META, &link)?;
                }
                Ok(())
            })?;
            if lost {
                return Err(self.lost());
            }
            if let Some(error) = trouble {
                return Err(error);
            }
            rest = later;
        }
        Ok(())
    }

    /// Todoist may have forgotten the UUIDs of old commands, so repeating one could apply it twice.
    /// All but the creates simply follow from the state again. For a create, the item it may have made is
    /// searched by its text and age.
    async fn renew_old_commands(&mut self, project: &str) -> Result<()> {
        let rows = self.rows()?;
        let old = |row: &&Row| row.pending() && now_ms() - row.command_at >= UUID_LIFE;
        let (creates, others): (Vec<&Row>, Vec<&Row>) =
            rows.iter().filter(old).partition(|row| row.item_id.is_none());
        for row in others {
            let sql = "UPDATE todoist SET command = NULL WHERE task_id = ?1";
            self.store.conn.execute(sql, [&row.task_id]).map_err(StoreError::from)?;
        }
        if creates.is_empty() {
            return Ok(());
        }
        let body = self.sync(&[("sync_token", "*"), ("resource_types", r#"["items"]"#)]).await?;
        let mut items = list(&body, "items")?.clone();
        items.extend(self.finished(project, &creates).await?);
        let mut taken: HashSet<String> = rows.iter().filter_map(|row| row.item_id.clone()).collect();
        for row in creates {
            let Some(command) = &row.command else { continue };
            let args = &command["args"];
            let ours = |item: &&Value| {
                let same = |key: &str| trimmed(&item[key]) == trimmed(&args[key]);
                let added = item["added_at"].as_str().and_then(|at| DateTime::parse_from_rfc3339(at).ok());
                item["project_id"] == project
                    && same("content")
                    && same("description")
                    // Both clocks may be a little off.
                    && added.is_some_and(|at| at.timestamp_millis() >= row.command_at - 5 * 60_000)
                    && item["id"].as_str().is_some_and(|id| !taken.contains(id))
            };
            let found: Vec<&Value> = items.iter().filter(ours).collect();
            let id = found.first().and_then(|item| item["id"].as_str()).map(String::from);
            self.store.write(|tx| match (found.as_slice(), &id) {
                ([_], id @ Some(_)) => accepted(tx, row, command, id.clone()),
                ([], _) => freeze(tx, &row.task_id, &self::command("item_add", args.clone())),
                _ => {
                    let reason = "ada beberapa item yang sama di Todoist, jadi tidak dikirim ulang";
                    let sql = "UPDATE todoist SET failed = ?2 WHERE task_id = ?1";
                    Ok(tx.execute(sql, [&row.task_id, reason]).map(drop)?)
                }
            })?;
            if let ([item], Some(id)) = (found.as_slice(), id) {
                if fate(item) == Some(Fate::Done) {
                    self.store.write(|tx| {
                        complete(tx, &row.task_id)?;
                        forget(tx, &row.task_id)
                    })?;
                    self.changed();
                }
                taken.insert(id);
            }
        }
        Ok(())
    }

    /// Finished items of the project since the oldest of these creates.
    async fn finished(&self, project: &str, creates: &[&Row]) -> Result<Vec<Value>> {
        let oldest = creates.iter().map(|row| row.command_at).min().unwrap_or_default();
        let (since, until) = (utc(oldest.max(now_ms() - 88 * DAY) - 5 * 60_000), utc(now_ms() + DAY));
        let mut items = Vec::new();
        let mut cursor = String::new();
        loop {
            let mut query =
                vec![("project_id", project), ("since", &since), ("until", &until), ("limit", "200")];
            if !cursor.is_empty() {
                query.push(("cursor", &cursor));
            }
            let Some(body) = self.get("tasks/completed/by_completion_date", &query).await? else {
                return Ok(items);
            };
            items.extend(list(&body, "items")?.iter().cloned());
            match body["next_cursor"].as_str() {
                Some(next) => cursor = next.to_owned(),
                None => return Ok(items),
            }
        }
    }

    // ---- requests --------------------------------------------------------------------

    async fn sync(&self, form: &[(&str, &str)]) -> Result<Value> {
        let request = self.http.post(format!("{}/sync", self.config.base_url)).form(form);
        self.send(request).await?.ok_or_else(|| MirrorError::Refused("alamat tidak ditemukan".into()))
    }

    /// `None` if there is no such thing.
    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Option<Value>> {
        self.send(self.http.get(format!("{}/{path}", self.config.base_url)).query(query)).await
    }

    async fn send(&self, request: reqwest::RequestBuilder) -> Result<Option<Value>> {
        let uncertain = |e: reqwest::Error| MirrorError::Uncertain(e.without_url().to_string());
        let response = match request.bearer_auth(&self.config.token).send().await {
            Ok(response) => response,
            Err(e) if e.is_connect() => return Err(MirrorError::Offline),
            Err(e) if e.is_timeout() => return Err(MirrorError::Uncertain("waktu tunggu habis".into())),
            Err(e) => return Err(uncertain(e)),
        };
        let status = response.status().as_u16();
        let header = response.headers().get("retry-after").and_then(|v| v.to_str().ok()?.parse().ok());
        let body = response.json::<Value>().await;
        if status == 200 {
            return body.map(Some).map_err(uncertain);
        }
        let body = body.unwrap_or_default();
        Err(match status {
            404 => return Ok(None),
            401 => MirrorError::Fatal("Token Todoist ditolak".into()),
            429 => {
                let asked = header.or_else(|| body["error_extra"]["retry_after"].as_u64());
                MirrorError::Throttled(asked.map(Duration::from_secs))
            }
            400..500 => MirrorError::Refused(reason(&body)),
            _ => MirrorError::Uncertain(format!("HTTP {status}")),
        })
    }

    // ---- state -----------------------------------------------------------------------

    fn rows(&self) -> Result<Vec<Row>> {
        self.read_rows().map_err(MirrorError::Store)
    }

    fn read_rows(&self) -> std::result::Result<Vec<Row>, StoreError> {
        let mut stmt = self.store.conn.prepare_cached(
            "SELECT task_id, item_id, sent, command, command_at, failed, removed_at, deleted_on
             FROM todoist ORDER BY command_at, rowid",
        )?;
        let mut rows = stmt.query([])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let json = |text: Option<String>| text.map(|t| serde_json::from_str(&t)).transpose();
            out.push(Row {
                task_id: r.get(0)?,
                item_id: r.get(1)?,
                sent: json(r.get(2)?)?,
                command: json(r.get(3)?)?,
                command_at: r.get::<_, Option<i64>>(4)?.unwrap_or_default(),
                failed: r.get(5)?,
                removed_at: r.get(6)?,
                deleted_on: r.get(7)?,
            });
        }
        Ok(out)
    }

    fn changed(&self) {
        self.changes.send_modify(|n| *n += 1);
    }

    fn publish(&mut self, trouble: Option<&MirrorError>) -> Result<()> {
        let rows = self.rows()?;
        let count = rows.iter().filter(|row| row.pending()).count() as u32;
        let problem = rows.iter().find_map(|row| Some((row, row.failed.as_ref()?)));
        let status = match (trouble, problem) {
            (Some(MirrorError::Offline), _) => Status::Offline { count },
            (Some(error @ (MirrorError::Fatal(_) | MirrorError::Refused(_) | MirrorError::Store(_))), _) => {
                Status::Failed { count, reason: error.to_string() }
            }
            (_, Some((row, reason))) => {
                let title = self.store.task(&row.task_id)?.map_or("Tugas".into(), |t| title(&t));
                Status::Failed { count, reason: format!("{title}: {reason}") }
            }
            // A hiccup is not worth alarming anyone about, a lasting one is.
            (Some(error), _) if self.failures >= 3 => Status::Failed { count, reason: error.to_string() },
            _ if count > 0 || !self.synced_once => Status::Pending { count },
            _ => Status::Synced,
        };
        self.status.send_if_modified(|current| {
            let changed = *current != status;
            *current = status;
            changed
        });
        Ok(())
    }

    /// Whether Today differs from what Todoist has.
    fn outdated(&self) -> bool {
        // The project only matters for the content of a create, not for whether one is due.
        let planned = self.plan("", Local::now().date_naive()).is_ok_and(|plan| !plan.is_empty());
        planned || self.rows().is_ok_and(|rows| rows.iter().any(Row::pending))
    }

    /// Runs until every signal sender is gone.
    pub async fn run(mut self, signals: &mut mpsc::UnboundedReceiver<Signal>) {
        let mut next = Instant::now();
        let mut trouble: Option<MirrorError> = None;
        loop {
            let halted = matches!(trouble, Some(MirrorError::Fatal(_)));
            tokio::select! {
                signal = signals.recv() => match signal {
                    None => return,
                    Some(Signal::Changed) if trouble.is_none() => {
                        if self.outdated() {
                            next = next.min(Instant::now() + self.config.debounce);
                        }
                    }
                    Some(Signal::Focused) if !matches!(trouble, Some(MirrorError::Throttled(_))) => {
                        next = Instant::now();
                    }
                    Some(Signal::Retry) => {
                        trouble = self.retry().err();
                        next = Instant::now();
                    }
                    Some(_) => {}
                },
                () = tokio::time::sleep_until(next), if !halted => {
                    trouble = self.round(Local::now().date_naive()).await.err();
                    self.failures = if trouble.is_some() { self.failures + 1 } else { 0 };
                    let _ = self.publish(trouble.as_ref());
                    next = Instant::now() + self.pause(trouble.as_ref());
                }
            }
        }
    }

    fn pause(&self, trouble: Option<&MirrorError>) -> Duration {
        let Some(trouble) = trouble else {
            let waiting = self.rows().is_ok_and(|rows| rows.iter().any(|row| row.removed_at.is_some()));
            return if waiting { self.config.recheck } else { self.config.poll };
        };
        let grown = (self.config.retry * 2u32.pow(self.failures.min(8))).min(self.config.retry_max);
        let asked = match trouble {
            MirrorError::Throttled(Some(asked)) => *asked,
            _ => Duration::ZERO,
        };
        grown.max(asked) + jitter(self.config.retry / 4)
    }
}

/// What to do for a task that is in Today.
fn wanted(task: &Task, row: Option<&Row>, project: &str, today: NaiveDate) -> Option<Action> {
    let content = content(task);
    let with = |key: &str, id: &str| {
        let mut args = content.clone();
        args[key] = id.into();
        args
    };
    let Some(row) = row else { return Some(Action::Send("item_add", with("project_id", project))) };
    if row.pending() || row.removed_at.is_some() {
        return None;
    }
    let (kind, args) = match &row.item_id {
        // Deleted there: the user does not want to see it again today.
        None if row.deleted_on == Some(today.to_string()) => return None,
        None => ("item_add", with("project_id", project)),
        Some(_) if row.sent.as_ref() == Some(&content) => {
            return row.failed.is_some().then_some(Action::Settle);
        }
        Some(id) => ("item_update", with("id", id)),
    };
    unless_refused(row, kind, args)
}

/// What to do about a task that left Today.
fn unwanted(row: &Row, closed: bool, today: NaiveDate) -> Option<Action> {
    if row.pending() || row.removed_at.is_some() {
        return None;
    }
    let Some(id) = &row.item_id else {
        return (row.deleted_on != Some(today.to_string())).then_some(Action::Forget);
    };
    unless_refused(row, if closed { "item_complete" } else { "item_delete" }, json!({ "id": id }))
}

/// Repeating what Todoist refused cannot help until something about it changes.
fn unless_refused(row: &Row, kind: &'static str, args: Value) -> Option<Action> {
    let refused = |c: &Value| c["type"] == kind && content_of(&c["args"]) == content_of(&args);
    let same = row.failed.is_some() && row.command.as_ref().is_some_and(refused);
    (!same).then_some(Action::Send(kind, args))
}

fn title(task: &Task) -> String {
    let title = task.fields.title.trim();
    if title.is_empty() { "Tanpa judul".into() } else { title.chars().take(MAX_TITLE).collect() }
}

/// The part of a task that Todoist shows. The time is a floating one, which every device reads as local.
fn content(task: &Task) -> Value {
    let due = task.fields.due.as_ref().and_then(|due| due.local()).map(|(date, time)| match time {
        Some(time) => json!({ "date": date.and_time(time).format("%Y-%m-%dT%H:%M:%S").to_string() }),
        None => json!({ "date": date.to_string() }),
    });
    let priority = match task.fields.priority.as_deref() {
        Some("Tinggi") => 4,
        Some("Sedang") => 3,
        Some("Rendah") => 2,
        _ => 1,
    };
    let note: String = task.fields.note.chars().take(MAX_NOTE).collect();
    json!({ "content": title(task), "description": note, "due": due, "priority": priority })
}

/// Command arguments without the IDs.
fn content_of(args: &Value) -> Value {
    let mut content = args.clone();
    if let Some(map) = content.as_object_mut() {
        map.remove("id");
        map.remove("project_id");
    }
    content
}

fn command(kind: &str, args: Value) -> Value {
    let mut command = json!({ "type": kind, "uuid": Uuid::new_v4().to_string(), "args": args });
    if kind.ends_with("_add") {
        command["temp_id"] = Uuid::new_v4().to_string().into();
    }
    command
}

fn freeze(tx: &Transaction, task_id: &str, command: &Value) -> std::result::Result<(), StoreError> {
    tx.execute(
        "INSERT INTO todoist (task_id, command, command_at) VALUES (?1, ?2, ?3)
         ON CONFLICT (task_id) DO UPDATE SET
             command = excluded.command, command_at = excluded.command_at, failed = NULL, deleted_on = NULL",
        params![task_id, command.to_string(), now_ms()],
    )?;
    Ok(())
}

/// Todoist carried out the command. `id` is the item a create made.
fn accepted(
    tx: &Transaction,
    row: &Row,
    command: &Value,
    id: Option<String>,
) -> std::result::Result<(), StoreError> {
    match command["type"].as_str() {
        Some("item_complete") => forget(tx, &row.task_id),
        Some("item_delete") => removed(tx, &row.task_id),
        _ => {
            tx.execute(
                "UPDATE todoist SET item_id = COALESCE(?2, item_id), sent = ?3, command = NULL WHERE task_id = ?1",
                params![row.task_id, id, content_of(&command["args"]).to_string()],
            )?;
            Ok(())
        }
    }
}

fn forget(tx: &Transaction, task_id: &str) -> std::result::Result<(), StoreError> {
    tx.execute("DELETE FROM todoist WHERE task_id = ?1", [task_id])?;
    Ok(())
}

fn removed(tx: &Transaction, task_id: &str) -> std::result::Result<(), StoreError> {
    let sql = "UPDATE todoist SET command = NULL, removed_at = ?2 WHERE task_id = ?1";
    tx.execute(sql, params![task_id, now_ms()])?;
    Ok(())
}

fn deleted_there(tx: &Transaction, task_id: &str, today: NaiveDate) -> std::result::Result<(), StoreError> {
    tx.execute(
        "UPDATE todoist SET item_id = NULL, sent = NULL, command = NULL, failed = NULL, deleted_on = ?2
         WHERE task_id = ?1",
        params![task_id, today.to_string()],
    )?;
    Ok(())
}

fn fate(item: &Value) -> Option<Fate> {
    if item["is_deleted"] == true {
        return Some(Fate::Deleted);
    }
    (item["checked"] == true).then_some(Fate::Done)
}

fn verdict(body: &Value, command: &Value) -> Verdict {
    let status = &body["sync_status"][command["uuid"].as_str().unwrap_or_default()];
    if status == "ok" {
        let Some(temp_id) = command["temp_id"].as_str() else { return Verdict::Done(None) };
        return match body["temp_id_mapping"][temp_id].as_str() {
            Some(id) => Verdict::Done(Some(id.to_owned())),
            None => Verdict::Unknown(malformed("temp_id_mapping")),
        };
    }
    match status["http_code"].as_u64() {
        Some(429) => {
            let asked = status["error_extra"]["retry_after"].as_u64();
            Verdict::Unknown(MirrorError::Throttled(asked.map(Duration::from_secs)))
        }
        Some(400..500) => Verdict::Refused {
            tag: status["error_tag"].as_str().unwrap_or_default().into(),
            message: reason(status),
        },
        _ => Verdict::Unknown(MirrorError::Uncertain(reason(status))),
    }
}

fn reason(error: &Value) -> String {
    error["error"].as_str().unwrap_or("tanpa penjelasan").to_owned()
}

fn list<'a>(body: &'a Value, key: &str) -> Result<&'a Vec<Value>> {
    body[key].as_array().ok_or_else(|| malformed(key))
}

fn malformed(what: &str) -> MirrorError {
    MirrorError::Uncertain(format!("\"{what}\" tidak ada di jawaban"))
}

fn trimmed(text: &Value) -> &str {
    text.as_str().unwrap_or_default().trim()
}

fn utc(ms: i64) -> String {
    let at: DateTime<Utc> = DateTime::from_timestamp_millis(ms).unwrap_or_default();
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}
