//! Runs the Todoist mirror on a thread of its own, so that nothing it does can hold up the Notion sync.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use picu_core::{Mirror, MirrorConfig, Signal, Status, keychain};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::watch;

use crate::{Shell, config};

pub struct Todoist {
    /// The project to mirror, or `None` while the feature is off.
    project: watch::Sender<Option<String>>,
    signals: UnboundedSender<Signal>,
    /// `None` while the feature is off.
    status: Mutex<Option<Status>>,
}

impl Todoist {
    pub fn signal(&self, signal: Signal) {
        // Nobody listens while it is off, and they would only pile up.
        if self.project.borrow().is_some() {
            let _ = self.signals.send(signal);
        }
    }
}

pub fn setup(app: &AppHandle, dir: &Path) -> std::io::Result<()> {
    // An unreadable file is reported by the Notion sync, which cannot run without it.
    let project = enabled(&config::read(dir).unwrap_or_default()["todoist"]);
    let status = project.as_ref().map(|_| Status::Pending { count: 0 });
    let (project, wanted) = watch::channel(project);
    let (signals, receiver) = unbounded_channel();
    app.manage(Todoist { project, signals, status: Mutex::new(status) });
    let (app, dir) = (app.clone(), dir.to_owned());
    std::thread::Builder::new().name("todoist".into()).spawn(move || run(&app, &dir, wanted, receiver))?;
    Ok(())
}

/// The mirror's status, `None` if it is off, after switching it if `on` is given.
#[tauri::command]
pub fn todoist(app: AppHandle, state: State<Todoist>, on: Option<bool>) -> Result<Option<Status>, String> {
    if let Some(on) = on {
        let dir = crate::data_dir(&app).map_err(|e| e.to_string())?;
        let failed = |e: std::io::Error| format!("Pengaturan Todoist tidak tersimpan: {e}");
        let project = project(&config::read(&dir).map_err(failed)?["todoist"]);
        config::set(&dir, "todoist", json!({ "project": project, "enabled": on })).map_err(failed)?;
        *state.status.lock().unwrap_or_else(PoisonError::into_inner) =
            on.then_some(Status::Pending { count: 0 });
        state.project.send_replace(on.then_some(project));
    }
    Ok(state.status.lock().unwrap_or_else(PoisonError::into_inner).clone())
}

/// A trial on another data folder must never end up in the real project.
fn project(block: &Value) -> String {
    let fallback = if std::env::var_os("PICU_DIR").is_some() { "Picu Uji" } else { "Picu" };
    block["project"].as_str().map(str::trim).filter(|name| !name.is_empty()).unwrap_or(fallback).to_owned()
}

/// The feature is off without a block, and on with one unless it says otherwise.
fn enabled(block: &Value) -> Option<String> {
    (block.is_object() && block["enabled"] != false).then(|| project(block))
}

fn run(
    app: &AppHandle,
    dir: &Path,
    mut wanted: watch::Receiver<Option<String>>,
    mut signals: UnboundedReceiver<Signal>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(e) => return publish(app, Status::Failed { count: 0, reason: e.to_string() }),
    };
    runtime.block_on(async {
        // Switching it on by hand is also a request to go on after an error.
        let mut by_hand = false;
        loop {
            let project = wanted.borrow_and_update().clone();
            // Switching off drops the mirror wherever it is. It resumes as it would after a force quit.
            let mirror = async {
                match &project {
                    Some(project) => mirror(app, dir, project, by_hand, &mut signals).await,
                    None => {
                        // The last word, in case a status was still on its way to the window.
                        let _ = app.emit("todoist", None::<Status>);
                        std::future::pending().await
                    }
                }
            };
            tokio::select! {
                changed = wanted.changed() => if changed.is_err() { return },
                () = mirror => return,
            }
            by_hand = true;
        }
    });
}

async fn mirror(
    app: &AppHandle,
    dir: &Path,
    project: &str,
    by_hand: bool,
    signals: &mut UnboundedReceiver<Signal>,
) {
    let mut retry = by_hand;
    loop {
        match start(dir, project, retry) {
            Ok(mirror) => {
                let (mut status, mut changes) = (mirror.status(), mirror.changes());
                publish(app, status.borrow_and_update().clone());
                let statuses = async {
                    while status.changed().await.is_ok() {
                        let now = status.borrow_and_update().clone();
                        publish(app, now);
                    }
                };
                let completions = async {
                    while changes.changed().await.is_ok() {
                        // The outbox has something new for Notion.
                        app.state::<Shell>().signal(Signal::Changed);
                        crate::changed(app);
                    }
                };
                tokio::join!(mirror.run(signals), statuses, completions);
                return;
            }
            Err(reason) => publish(app, Status::Failed { count: 0, reason }),
        }
        loop {
            match signals.recv().await {
                None => return,
                Some(Signal::Retry) => break,
                Some(_) => {}
            }
        }
        retry = true;
    }
}

fn start(dir: &Path, project: &str, retry: bool) -> Result<Mirror, String> {
    let config = MirrorConfig::new(keychain::todoist_token()?, project.into());
    let mut mirror = Mirror::open(&dir.join("picu.db"), config).map_err(|e| e.to_string())?;
    if retry {
        mirror.retry().map_err(|e| e.to_string())?;
    }
    Ok(mirror)
}

fn publish(app: &AppHandle, status: Status) {
    let state = app.state::<Todoist>();
    {
        let mut current = state.status.lock().unwrap_or_else(PoisonError::into_inner);
        // It may have been switched off a moment ago.
        if current.is_none() {
            return;
        }
        *current = Some(status.clone());
    }
    let _ = app.emit("todoist", Some(status));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_unless_the_block_is_there() {
        assert_eq!(enabled(&json!({})["todoist"]), None);
        assert_eq!(enabled(&json!({ "project": "A" })).as_deref(), Some("A"));
        assert_eq!(enabled(&json!({ "project": "A", "enabled": false })), None);
        assert!(enabled(&json!({ "project": " " })).is_some_and(|name| name.starts_with("Picu")));
    }
}
