//! Trial shell for iPad, iPhone and Android: the command bridge and a thread that runs the sync engine.
//! No menu bar, Quick Add panel, reminders, calendar, Todoist or lectures.

#[cfg(target_os = "android")]
mod device;
mod keychain;

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use picu_core::{App, Client, Command, Config, Engine, Signal, Status, Store, Timing};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

struct Shell {
    app: Mutex<App>,
    status: Mutex<Status>,
    signals: UnboundedSender<Signal>,
}

impl Shell {
    fn signal(&self, signal: Signal) {
        let _ = self.signals.send(signal);
    }
}

#[tauri::command]
fn call(shell: State<Shell>, command: Command) -> Result<Value, String> {
    let signal = command.signal();
    let result = shell.app.lock().unwrap_or_else(PoisonError::into_inner).run(command);
    let result = result.map_err(|e| e.to_string())?;
    if let Some(signal) = signal {
        shell.signal(signal);
    }
    Ok(result)
}

#[tauri::command]
fn status(shell: State<Shell>) -> Status {
    shell.status.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// The time a device sleeps does not count for the engine, so coming back always asks Notion.
#[tauri::command]
fn visible(shell: State<Shell>, visible: bool) {
    shell.signal(Signal::Visible(visible));
    if visible {
        shell.signal(Signal::Focused);
    }
}

/// Opens the Notion app if it is there, and otherwise the browser.
#[tauri::command]
fn open_in_notion(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("Tautan Notion tidak valid".into());
    }
    #[cfg(target_os = "ios")]
    {
        use objc2_foundation::{MainThreadMarker, NSDictionary, NSString, NSURL};
        use objc2_ui_kit::UIApplication;

        let url = NSURL::URLWithString(&NSString::from_str(url)).ok_or("Tautan Notion tidak valid")?;
        // Commands that are not async run on the main thread.
        let main = MainThreadMarker::new().ok_or("Tautan Notion tidak bisa dibuka")?;
        // SAFETY: the options are empty, so their types cannot be wrong.
        unsafe {
            UIApplication::sharedApplication(main).openURL_options_completionHandler(
                &url,
                &NSDictionary::new(),
                None,
            );
        }
        Ok(())
    }
    #[cfg(target_os = "android")]
    return device::open(url);
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    Err("Hanya untuk ponsel dan tablet".into())
}

/// Todoist, the calendar and the lectures: `null` is how the page knows that they are off.
#[tauri::command]
fn todoist() -> Option<Status> {
    None
}

#[tauri::command]
fn calendar() -> Option<Status> {
    None
}

#[tauri::command]
fn lectures() -> Option<Status> {
    None
}

#[tauri::command]
fn clicked_lecture() -> Option<String> {
    None
}

/// There is no global Quick Add shortcut and no opening at login.
#[tauri::command]
fn shortcut() -> &'static str {
    ""
}

#[tauri::command]
fn login_item() -> bool {
    false
}

/// Stays in the Keychain (Android: encrypted by its Keystore) and in memory: never in a log, an error or an answer to the page.
#[tauri::command]
fn save_token(shell: State<Shell>, token: String) -> Result<(), String> {
    let token = token.trim();
    if token.is_empty() {
        return Err("Token masih kosong".into());
    }
    keychain::save(token)?;
    shell.signal(Signal::Retry);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "android")]
    let builder = builder.plugin(device::init());
    builder
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let mut store = Store::open(&dir.join("picu.db"))?;
            // Before the engine starts: only the Mac makes the next task of a series.
            store.follow()?;
            let (signals, receiver) = unbounded_channel();
            app.manage(Shell {
                app: Mutex::new(App::new(store)),
                status: Mutex::new(Status::Synced),
                signals,
            });
            // For trials: forget the token and ask for a new one.
            if std::env::var_os("PICU_ASK_TOKEN").is_some() {
                keychain::forget();
            }
            let page = if keychain::token().is_err() { "index.html#token" } else { "index.html" };
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App(page.into())).build()?;
            let handle = app.handle().clone();
            std::thread::Builder::new().name("sync".into()).spawn(move || sync(&handle, &dir, receiver))?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            call,
            status,
            visible,
            open_in_notion,
            todoist,
            calendar,
            lectures,
            clicked_lecture,
            shortcut,
            login_item,
            save_token
        ])
        .run(tauri::generate_context!())
        .expect("failed to start");
}

fn sync(app: &AppHandle, dir: &Path, mut signals: UnboundedReceiver<Signal>) {
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(e) => return publish(app, Status::Failed { count: 0, reason: e.to_string() }),
    };
    runtime.block_on(async {
        loop {
            let reason = match start(dir) {
                Ok(engine) => {
                    let (mut status, mut changes) = (engine.status(), engine.changes());
                    let mut refreshed = engine.refreshed();
                    publish(app, status.borrow_and_update().clone());
                    let handle = app.clone();
                    tokio::spawn(async move {
                        while status.changed().await.is_ok() {
                            let now = status.borrow_and_update().clone();
                            publish(&handle, now);
                        }
                    });
                    let handle = app.clone();
                    tokio::spawn(async move {
                        while changes.changed().await.is_ok() {
                            let _ = handle.emit("changed", ());
                        }
                    });
                    let handle = app.clone();
                    tokio::spawn(async move {
                        while refreshed.changed().await.is_ok() {
                            let failure = refreshed.borrow_and_update().clone();
                            let _ = handle.emit("refreshed", failure);
                        }
                    });
                    return engine.run(signals).await;
                }
                Err(reason) => reason,
            };
            publish(app, Status::Failed { count: 0, reason: reason.clone() });
            // The app keeps working locally; try again when the user asks to.
            loop {
                match signals.recv().await {
                    None => return,
                    Some(Signal::Retry) => break,
                    Some(Signal::Focused) => drop(app.emit("refreshed", &reason)),
                    Some(_) => {}
                }
            }
        }
    });
}

fn start(dir: &Path) -> Result<Engine, String> {
    // Nothing can be copied into the folder of an Android app, so there the IDs come with the build.
    let config = std::fs::read_to_string(dir.join("config.json"))
        .ok()
        .or(option_env!("PICU_CONFIG").map(String::from))
        .ok_or("Database Notion belum diatur")?;
    let config: Value =
        serde_json::from_str(&config).map_err(|e| format!("config.json tidak terbaca: {e}"))?;
    let id = |key: &str| {
        config[key].as_str().map(String::from).ok_or_else(|| format!("config.json tidak memuat \"{key}\""))
    };
    let config = Config::new(keychain::token()?, id("tasks")?, id("projects")?);
    let client = Client::new(config).map_err(|e| e.to_string())?;
    Engine::open(&dir.join("picu.db"), client, Timing::default()).map_err(|e| e.to_string())
}

fn publish(app: &AppHandle, status: Status) {
    *app.state::<Shell>().status.lock().unwrap_or_else(PoisonError::into_inner) = status.clone();
    let _ = app.emit("status", status);
}
