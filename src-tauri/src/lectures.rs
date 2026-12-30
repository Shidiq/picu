//! Runs the engine of the Kuliah page on a thread of its own, so that nothing it does can hold up the tasks.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use picu_core::lectures::{Engine, Lectures as Store, timing};
use picu_core::{Client, Config, Signal, Status, keychain};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::watch;

use crate::{Shell, config};

const FILE: &str = "lectures.db";

pub struct Lectures {
    on: watch::Sender<bool>,
    signals: UnboundedSender<Signal>,
    /// `None` while the feature is off.
    status: Mutex<Option<Status>>,
    /// The lecture whose notification was clicked, until the page asks for it.
    clicked: Mutex<Option<String>>,
}

impl Lectures {
    pub fn signal(&self, signal: Signal) {
        // Nobody listens while it is off, and they would only pile up.
        if *self.on.borrow() {
            let _ = self.signals.send(signal);
        }
    }
}

/// Must run after the shell is managed and before the first `refresh`, which plans the reminders.
pub fn setup(app: &AppHandle, dir: &Path) -> std::io::Result<()> {
    // An unreadable file is reported by the Notion sync, which cannot run without it.
    let on = config::read(dir).unwrap_or_default()["lectures"]["enabled"] == true;
    if on {
        // The thread meets the same trouble and reports it.
        let _ = attach(app, dir);
    }
    let (on, wanted) = watch::channel(on);
    let status = on.borrow().then_some(Status::Pending { count: 0 });
    let (signals, receiver) = unbounded_channel();
    app.manage(Lectures { on, signals, status: Mutex::new(status), clicked: Mutex::new(None) });
    let (app, dir) = (app.clone(), dir.to_owned());
    std::thread::Builder::new().name("lectures".into()).spawn(move || run(&app, &dir, wanted, receiver))?;
    Ok(())
}

/// Gives the command layer its own connection.
fn attach(app: &AppHandle, dir: &Path) -> Result<(), String> {
    let store = Store::open(&dir.join(FILE)).map_err(|e| e.to_string())?;
    app.state::<Shell>().app.lock().unwrap_or_else(PoisonError::into_inner).set_lectures(Some(store));
    Ok(())
}

/// The status, `None` if it is off, after switching it if `on` is given.
#[tauri::command]
pub fn lectures(app: AppHandle, state: State<Lectures>, on: Option<bool>) -> Result<Option<Status>, String> {
    if let Some(on) = on {
        let dir = crate::data_dir(&app).map_err(|e| e.to_string())?;
        let failed = |e: std::io::Error| format!("Pengaturan Kuliah tidak tersimpan: {e}");
        let mut block = config::read(&dir).map_err(failed)?["lectures"].take();
        if on {
            config::lectures(&block)?;
            attach(&app, &dir)?;
        }
        if block.is_object() {
            block["enabled"] = on.into();
            config::set(&dir, "lectures", block).map_err(failed)?;
        }
        if !on {
            app.state::<Shell>().app.lock().unwrap_or_else(PoisonError::into_inner).set_lectures(None);
        }
        *state.status.lock().unwrap_or_else(PoisonError::into_inner) =
            on.then_some(Status::Pending { count: 0 });
        state.on.send_replace(on);
        // The reminders come or go with it.
        crate::refresh(&app);
    }
    Ok(state.status.lock().unwrap_or_else(PoisonError::into_inner).clone())
}

/// Remembers the lecture and tells the page. macOS may have started Picu for this very click, and the
/// page is not listening yet then: it asks once it is.
pub fn clicked(app: &AppHandle, id: &str) {
    *app.state::<Lectures>().clicked.lock().unwrap_or_else(PoisonError::into_inner) = Some(id.into());
    let _ = app.emit_to("main", "lecture", ());
}

#[tauri::command]
pub fn clicked_lecture(state: State<Lectures>) -> Option<String> {
    state.clicked.lock().unwrap_or_else(PoisonError::into_inner).take()
}

fn run(
    app: &AppHandle,
    dir: &Path,
    mut wanted: watch::Receiver<bool>,
    mut signals: UnboundedReceiver<Signal>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(e) => return publish(app, Status::Failed { count: 0, reason: e.to_string() }),
    };
    runtime.block_on(async {
        loop {
            let on = *wanted.borrow_and_update();
            // Switching off drops the engine wherever it is. It resumes as it would after a force quit.
            let engine = async {
                if on {
                    engine(app, dir, &mut signals).await;
                } else {
                    // The last word, in case a status was still on its way to the window.
                    let _ = app.emit("lectures", None::<Status>);
                    std::future::pending().await
                }
            };
            tokio::select! {
                changed = wanted.changed() => if changed.is_err() { return },
                () = engine => return,
            }
        }
    });
}

async fn engine(app: &AppHandle, dir: &Path, signals: &mut UnboundedReceiver<Signal>) {
    loop {
        match start(dir) {
            Ok(engine) => {
                let (mut status, mut changes) = (engine.status(), engine.changes());
                publish(app, status.borrow_and_update().clone());
                let statuses = async {
                    while status.changed().await.is_ok() {
                        let now = status.borrow_and_update().clone();
                        publish(app, now);
                    }
                };
                let news = async {
                    while changes.changed().await.is_ok() {
                        crate::changed(app);
                    }
                };
                tokio::join!(engine.run(signals), statuses, news);
                return;
            }
            Err(reason) => publish(app, Status::Failed { count: 0, reason }),
        }
        // The rest of the app keeps working; try again when the user asks to.
        loop {
            match signals.recv().await {
                None => return,
                Some(Signal::Retry) => break,
                Some(_) => {}
            }
        }
        if attach(app, dir).is_ok() {
            crate::changed(app);
        }
    }
}

fn start(dir: &Path) -> Result<Engine, String> {
    let config = config::read(dir).map_err(|e| format!("config.json tidak terbaca: {e}"))?;
    let (logs, offerings) = config::lectures(&config["lectures"])?;
    let client = Client::new(Config::new(keychain::token()?, logs, offerings)).map_err(|e| e.to_string())?;
    Engine::open(&dir.join(FILE), client, timing()).map_err(|e| e.to_string())
}

fn publish(app: &AppHandle, status: Status) {
    {
        let state = app.state::<Lectures>();
        let mut current = state.status.lock().unwrap_or_else(PoisonError::into_inner);
        // It may have been switched off a moment ago.
        if current.is_none() {
            return;
        }
        *current = Some(status.clone());
    }
    let _ = app.emit("lectures", Some(status));
}
