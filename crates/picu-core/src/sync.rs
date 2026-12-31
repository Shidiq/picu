//! The sync engine: sends the outbox, pulls changes, and reconciles deletions.
//! It runs one request at a time, so a pull can never interleave with our own writes.

use std::collections::HashSet;
use std::fs::File;
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use serde::Serialize;
use serde_json::json;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use crate::model::{Patch, Schema};
use crate::notion::{ApiError, Client, PARENT, RemotePage, jitter, unknown_options};
use crate::store::{Entry, Op, Store, StoreError, now_ms};

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Api(#[from] ApiError),
    #[error("Sinkronisasi sudah berjalan di proses lain")]
    AlreadyRunning,
    #[error("Berkas kunci sinkronisasi tidak bisa dibuka: {0}")]
    Lock(std::io::Error),
}

type Result<T> = std::result::Result<T, SyncError>;

#[derive(Clone, Debug)]
pub struct Timing {
    /// Waits between searches for a create whose outcome is unknown.
    pub verify: [Duration; 3],
    /// A create is repeated only this long after it was sent. Notion may work on a
    /// request for up to 60 seconds, even when we are no longer listening, and its index
    /// may lag after that. Must stay well above the request timeout.
    pub settle: Duration,
    /// Query results may lag behind our own writes for this long.
    pub grace: Duration,
    /// Incremental pulls look this far back.
    pub overlap: TimeDelta,
    pub pull_visible: Duration,
    pub pull_background: Duration,
    pub reconcile: Duration,
    pub retry: Duration,
    pub retry_max: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        let secs = Duration::from_secs;
        Timing {
            verify: [secs(2), secs(5), secs(15)],
            settle: secs(120),
            grace: secs(10),
            overlap: TimeDelta::minutes(5),
            pull_visible: secs(60),
            pull_background: secs(5 * 60),
            reconcile: secs(6 * 3600),
            retry: secs(2),
            retry_max: secs(5 * 60),
        }
    }
}

/// What the UI shows in its sync indicator.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Status {
    Synced,
    Pending { count: u32 },
    Offline { count: u32 },
    Failed { count: u32, reason: String },
}

/// Events from the UI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Signal {
    /// The store has a new local change.
    Changed,
    Focused,
    Visible(bool),
    /// The user asked to try again after a failure.
    Retry,
}

pub struct Engine {
    store: Store,
    api: Client,
    timing: Timing,
    status: watch::Sender<Status>,
    /// Bumped whenever a sync may have changed what the UI shows.
    changes: watch::Sender<u64>,
    /// The answer to the last `Signal::Focused`: why it brought nothing, `None` if Notion answered.
    refreshed: watch::Sender<Option<String>>,
    /// Consecutive failed rounds of the run loop.
    failures: u32,
    /// Held for the engine's lifetime: two engines on one outbox could create duplicates.
    _lock: File,
}

impl Engine {
    pub fn open(path: &Path, api: Client, timing: Timing) -> Result<Self> {
        let lock = File::create(path.with_extension("lock")).map_err(SyncError::Lock)?;
        lock.try_lock().map_err(|e| match e {
            std::fs::TryLockError::WouldBlock => SyncError::AlreadyRunning,
            std::fs::TryLockError::Error(e) => SyncError::Lock(e),
        })?;
        let store = Store::open(path)?;
        let status = watch::Sender::new(Status::Synced);
        let (changes, refreshed) = (watch::Sender::new(0), watch::Sender::new(None));
        let mut engine = Engine { store, api, timing, status, changes, refreshed, failures: 0, _lock: lock };
        engine.publish(None)?;
        Ok(engine)
    }

    pub fn status(&self) -> watch::Receiver<Status> {
        self.status.subscribe()
    }

    pub fn changes(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    /// Notifies after every round that `Signal::Focused` asked for, also when nothing is new or it failed.
    pub fn refreshed(&self) -> watch::Receiver<Option<String>> {
        self.refreshed.subscribe()
    }

    /// Sends every queued change that is due. Stops early when nothing more can get through.
    pub async fn push(&mut self) -> Result<()> {
        while let Some(entry) = self.store.next_entry(now_ms())? {
            let error = match self.push_entry(&entry).await {
                Ok(()) => {
                    self.publish(None)?;
                    self.changed();
                    continue;
                }
                Err(SyncError::Api(error)) => error,
                Err(other) => return Err(other),
            };
            match error {
                ApiError::Rejected(_) | ApiError::NotFound => {
                    if entry.op == Op::Update {
                        // The page was read, so the outcome is known: let the next edit replace this one.
                        self.store.unsend(entry.seq)?;
                    }
                    self.store.fail(entry.seq, &error.to_string())?;
                    self.publish(None)?;
                }
                ApiError::Busy => self.postpone(&entry)?,
                ApiError::Uncertain { .. } => {
                    self.postpone(&entry)?;
                    return Err(error.into());
                }
                ApiError::Offline | ApiError::Throttled | ApiError::Fatal(_) => return Err(error.into()),
            }
        }
        Ok(())
    }

    async fn push_entry(&mut self, entry: &Entry) -> Result<()> {
        match entry.op {
            Op::Create => self.push_create(entry).await,
            Op::Update => self.push_update(entry).await,
            Op::Trash => {
                let page_id = self.page_id(entry)?;
                self.store.mark_sent(entry.seq)?;
                match self.api.trash(&page_id).await {
                    Ok(page) => Ok(self.store.finish(entry, &page)?),
                    Err(ApiError::NotFound) => Ok(self.store.forget(&entry.task_id)?),
                    Err(error) => Err(error.into()),
                }
            }
        }
    }

    async fn push_create(&mut self, entry: &Entry) -> Result<()> {
        let schema = self.cached_schema().await?;
        if !schema.has("Client ID") {
            let message = "Property \"Client ID\" belum ada di Notion, tugas baru belum bisa dikirim";
            return Err(ApiError::Fatal(message.into()).into());
        }
        if let Some(sent_at) = entry.sent_at {
            if let Some(page) = self.api.find(&schema, &entry.task_id).await? {
                return Ok(self.store.finish(entry, &page)?);
            }
            let settled = now_ms() - sent_at >= self.timing.settle.as_millis() as i64;
            let last = self.timing.verify.len() - 1;
            if !settled || (entry.misses as usize) < last {
                let wait = self.timing.verify[(entry.misses as usize).min(last)];
                return Ok(self.store.miss(entry.seq, after(wait))?);
            }
            self.store.unsend(entry.seq)?;
        }
        let Some(patch) = self.store.patch(entry.seq)? else { return Ok(()) };
        self.check_options(&patch).await?;
        if !self.settle_parent(entry, &schema).await? {
            return Ok(());
        }
        let Some(patch) = self.store.mark_sent(entry.seq)? else { return Ok(()) };
        let page = match self.api.create(&entry.task_id, &patch).await {
            Ok(page) => page,
            // Notion saved the page and told us where it is.
            Err(ApiError::Uncertain { committed_id: Some(id), .. }) => {
                self.api.page(&id).await.map_err(uncertain)?
            }
            Err(error) => return Err(self.after_failed_write(entry, error)?),
        };
        Ok(self.store.finish(entry, &page)?)
    }

    async fn push_update(&mut self, entry: &Entry) -> Result<()> {
        let page_id = self.page_id(entry)?;
        // Reading first shows what we are about to overwrite, and whether a lost request landed.
        // shortcut: an edit in Notion between this read and the write goes unlogged; the API has no If-Match.
        let page = self.api.page(&page_id).await?;
        if page.gone.is_some() {
            return Err(ApiError::Rejected(
                "page sudah tidak ada di Task Tracker (trash, arsip, atau dipindah)".into(),
            )
            .into());
        }
        self.store.absorb(&entry.task_id, &page)?;
        let Some(patch) = self.store.patch(entry.seq)? else { return Ok(()) };
        self.check_options(&patch).await?;
        let schema = self.cached_schema().await?;
        if !self.settle_parent(entry, &schema).await? {
            return Ok(());
        }
        let Some(patch) = self.store.mark_sent(entry.seq)? else { return Ok(()) };
        let current = page.fields.to_patch();
        if patch.iter().all(|(field, value)| current.get(field) == Some(value)) {
            return Ok(self.store.finish(entry, &page)?);
        }
        match self.api.update(&page_id, &patch).await {
            Ok(page) => Ok(self.store.finish(entry, &page)?),
            Err(error) => Err(self.after_failed_write(entry, error)?),
        }
    }

    /// Makes a queued parent something Notion accepts: the ID of a page that exists, or no change at all,
    /// because the task matters more than the link. `false` means the entry cannot be sent yet.
    async fn settle_parent(&mut self, entry: &Entry, schema: &Schema) -> Result<bool> {
        let queued = self.store.patch(entry.seq)?.and_then(|mut patch| patch.remove("parent"));
        let Some(queued) = queued else { return Ok(true) };
        let page_id = match queued.as_str() {
            _ if !schema.has(PARENT) => None,
            None => return Ok(true),
            Some(wanted) => {
                let known = self.store.parent(wanted)?;
                if known.as_ref().is_some_and(|task| task.page_id.is_none()) {
                    // The parent has to exist in Notion first.
                    self.postpone(entry)?;
                    return Ok(false);
                }
                let id = known.and_then(|task| task.page_id).unwrap_or_else(|| wanted.to_owned());
                match self.api.page(&id).await {
                    Ok(page) => page.gone.is_none().then_some(page.id),
                    Err(ApiError::NotFound) => None,
                    Err(error) => return Err(error.into()),
                }
            }
        };
        // Not if the user chose another parent in the meantime: then the next round looks again.
        Ok(self.store.settle_parent(entry, &queued, page_id)?)
    }

    /// Unless the outcome is unknown, the write did not happen and may be edited again.
    fn after_failed_write(&mut self, entry: &Entry, error: ApiError) -> Result<SyncError> {
        if !matches!(error, ApiError::Uncertain { .. }) {
            self.store.unsend(entry.seq)?;
        }
        Ok(error.into())
    }

    fn postpone(&mut self, entry: &Entry) -> Result<()> {
        let wait = (self.timing.retry * 2u32.pow(entry.attempts.min(8))).min(self.timing.retry_max);
        Ok(self.store.delay(entry.seq, after(wait + jitter(self.timing.retry / 4)))?)
    }

    fn page_id(&self, entry: &Entry) -> Result<String> {
        let task = self.store.task(&entry.task_id)?.ok_or(StoreError::NoSuchTask)?;
        Ok(task.page_id.ok_or(ApiError::Rejected("page belum ada di Notion".into()))?)
    }

    async fn check_options(&mut self, patch: &Patch) -> Result<()> {
        if unknown_options(patch, &self.cached_schema().await?).is_empty() {
            return Ok(());
        }
        let unknown = unknown_options(patch, &self.refresh_schema().await?);
        if unknown.is_empty() {
            return Ok(());
        }
        Err(ApiError::Rejected(format!("opsi tidak ada di Notion: {}", unknown.join(", "))).into())
    }

    async fn cached_schema(&mut self) -> Result<Schema> {
        match self.store.meta("schema")? {
            Some(schema) => Ok(schema),
            None => self.refresh_schema().await,
        }
    }

    async fn refresh_schema(&mut self) -> Result<Schema> {
        let schema = self.api.schema().await?;
        if self.store.meta("schema")?.as_ref() != Some(&schema) {
            self.store.set_meta("schema", &schema)?;
            self.changed();
        }
        Ok(schema)
    }

    /// Fetches projects and every task edited since the last pull (all tasks the first time).
    pub async fn pull(&mut self) -> Result<()> {
        let result = self.pull_changes().await;
        if let Err(SyncError::Api(ApiError::Rejected(_))) = &result {
            // Most likely a renamed or removed property: reading the schema names it.
            self.refresh_schema().await?;
        }
        result
    }

    async fn pull_changes(&mut self) -> Result<()> {
        let schema = self.cached_schema().await?;
        let projects = self.api.projects().await?;
        if self.store.replace_projects(&projects)? {
            self.changed();
        }

        let cursor: Option<DateTime<Utc>> = self.store.meta("pull_cursor")?;
        let filter = cursor.map(|at| {
            json!({ "timestamp": "last_edited_time",
                    "last_edited_time": { "on_or_after": (at - self.timing.overlap).to_rfc3339() } })
        });
        // The cursor is Notion's own clock, and moves only after a complete pull.
        let newest = self
            .fetch(&schema, filter)
            .await?
            .iter()
            .filter_map(|p| p.last_edited.parse::<DateTime<Utc>>().ok())
            .max();
        if newest > cursor {
            self.store.set_meta("pull_cursor", &newest)?;
        }
        Ok(())
    }

    /// Queries tasks and applies them batch by batch.
    async fn fetch(&mut self, schema: &Schema, filter: Option<serde_json::Value>) -> Result<Vec<RemotePage>> {
        let mut all = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let batch = self.api.tasks(schema, filter.clone(), cursor.as_deref()).await?;
            if self.store.apply_query(&batch.pages, self.timing.grace)? {
                self.changed();
            }
            all.extend(batch.pages);
            if batch.next.is_none() {
                return Ok(all);
            }
            cursor = batch.next;
        }
    }

    /// Finds tasks that vanished from Notion. A task is hidden only after its own page
    /// confirms it is gone; any error before that leaves everything as it is.
    pub async fn reconcile(&mut self) -> Result<()> {
        let schema = self.refresh_schema().await?;
        let status = |condition: serde_json::Value| json!({ "property": "Status", "status": condition });
        let active = json!({ "or": [
            status(json!({ "group_does_not_equal": "Complete" })), status(json!({ "is_empty": true })),
        ] });
        let known = self.store.active_pages()?;
        let seen: HashSet<String> =
            self.fetch(&schema, Some(active)).await?.into_iter().map(|p| p.id).collect();
        for (task_id, page_id) in known.iter().filter(|(_, page_id)| !seen.contains(page_id)) {
            let gone = match self.api.page(page_id).await {
                Ok(page) => match page.gone {
                    None => {
                        self.store.absorb(task_id, &page)?;
                        None
                    }
                    gone => gone,
                },
                Err(ApiError::NotFound) => Some("inaccessible"),
                Err(error) => return Err(error.into()),
            };
            if let Some(reason) = gone {
                self.store.hide(task_id, reason)?;
            }
            self.changed();
        }
        Ok(())
    }

    /// Runs until every signal sender is gone.
    pub async fn run(mut self, mut signals: mpsc::UnboundedReceiver<Signal>) {
        let (mut last_pull, mut last_reconcile): (Option<Instant>, Option<Instant>) = (None, None);
        let mut visible = true;
        let mut asked = false;
        let mut trouble: Option<SyncError> = None;
        loop {
            let interval = if visible { self.timing.pull_visible } else { self.timing.pull_background };
            let halted = matches!(trouble, Some(SyncError::Api(ApiError::Fatal(_))));
            let _ = self.publish(trouble.as_ref());
            if !halted {
                let due = |last: Option<Instant>, every| last.is_none_or(|at| at.elapsed() >= every);
                let result = async {
                    self.push().await?;
                    if due(last_pull, interval) {
                        self.pull().await?;
                        last_pull = Some(Instant::now());
                    }
                    if due(last_reconcile, self.timing.reconcile) {
                        self.reconcile().await?;
                        last_reconcile = Some(Instant::now());
                    }
                    Ok(())
                }
                .await;
                trouble = result.err();
                self.failures = if trouble.is_some() { self.failures + 1 } else { 0 };
                let _ = self.publish(trouble.as_ref());
            }
            if std::mem::take(&mut asked) {
                self.refreshed.send_replace(trouble.as_ref().map(ToString::to_string));
            }

            let halted = matches!(trouble, Some(SyncError::Api(ApiError::Fatal(_))));
            let retry = (self.timing.retry * 2u32.pow(self.failures.min(8))).min(self.timing.retry_max);
            let queued = self.store.next_due().ok().flatten();
            let wait = if trouble.is_some() {
                retry + jitter(self.timing.retry / 4)
            } else {
                let pull = interval.saturating_sub(last_pull.map_or(interval, |at| at.elapsed()));
                queued.map_or(pull, |at| pull.min(Duration::from_millis((at - now_ms()).max(0) as u64)))
            };
            tokio::select! {
                signal = signals.recv() => match signal {
                    None => return,
                    Some(Signal::Changed) => {}
                    Some(Signal::Focused) => {
                        last_pull = None;
                        asked = true;
                    }
                    Some(Signal::Visible(now)) => visible = now,
                    Some(Signal::Retry) => {
                        trouble = self.store.retry_failed().err().map(SyncError::Store);
                    }
                },
                () = tokio::time::sleep(wait), if !halted => {}
            }
        }
    }

    fn changed(&self) {
        self.changes.send_modify(|n| *n += 1);
    }

    fn publish(&mut self, trouble: Option<&SyncError>) -> Result<()> {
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

fn after(wait: Duration) -> i64 {
    now_ms() + wait.as_millis() as i64
}

/// The page exists but could not be read back: keep the create marked as sent.
fn uncertain(error: ApiError) -> ApiError {
    match error {
        ApiError::NotFound | ApiError::Rejected(_) => {
            ApiError::Uncertain { message: error.to_string(), committed_id: None }
        }
        other => other,
    }
}
