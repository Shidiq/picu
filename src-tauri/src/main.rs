//! Desktop shell: a window, the command bridge, and a thread that runs the sync engine.

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::{Mutex, PoisonError};

use picu_core::{App, Client, Command, Config, Engine, Signal, Status, Store, Timing};
use serde_json::Value;
use tauri::menu::{Menu, MenuItem, MenuItemKind};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

struct Shell {
    app: Mutex<App>,
    status: Mutex<Status>,
    signals: UnboundedSender<Signal>,
}

impl Shell {
    fn signal(&self, signal: Signal) {
        // The engine only goes away when the process does.
        let _ = self.signals.send(signal);
    }
}

/// Runs on the main thread on purpose: commands stay in the order they were typed,
/// and each one takes a few milliseconds of SQLite at most.
#[tauri::command]
fn call(shell: State<Shell>, command: Command) -> Result<Value, String> {
    let signal = command.signal();
    let mut app = shell.app.lock().unwrap_or_else(PoisonError::into_inner);
    let result = app.run(command).map_err(|e| e.to_string())?;
    if let Some(signal) = signal {
        shell.signal(signal);
    }
    Ok(result)
}

#[tauri::command]
fn status(shell: State<Shell>) -> Status {
    shell.status.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

#[tauri::command]
fn visible(shell: State<Shell>, visible: bool) {
    shell.signal(Signal::Visible(visible));
}

#[tauri::command]
fn open_in_notion(url: String) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("Tautan Notion tidak valid".into());
    }
    Process::new("/usr/bin/open").arg(url).spawn().map(drop).map_err(|e| e.to_string())
}

/// The standard menu, except that Undo is ours: the built-in item swallows Cmd+Z and only
/// knows about text. The page decides whether to undo typing or the last task change.
fn menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::default(app)?;
    for item in menu.items()? {
        if let MenuItemKind::Submenu(edit) = item
            && edit.text()? == "Edit"
        {
            edit.remove_at(0)?;
            edit.insert(&MenuItem::with_id(app, "undo", "Undo", true, Some("CmdOrCtrl+Z"))?, 0)?;
        }
    }
    Ok(menu)
}

fn main() {
    let app = tauri::Builder::default()
        .menu(menu)
        .on_menu_event(|app, event| {
            if event.id() == "undo" {
                let _ = app.emit("undo", ());
            }
        })
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let store = Store::open(&dir.join("picu.db"))?;
            let (signals, receiver) = unbounded_channel();
            app.manage(Shell {
                app: Mutex::new(App::new(store)),
                status: Mutex::new(Status::Synced),
                signals,
            });
            let handle = app.handle().clone();
            std::thread::Builder::new().name("sync".into()).spawn(move || sync(&handle, &dir, receiver))?;
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::Focused(true) => window.state::<Shell>().signal(Signal::Focused),
            WindowEvent::CloseRequested { api, .. } => {
                // Like other Mac apps, closing the window keeps the app and its sync alive.
                api.prevent_close();
                let _ = window.hide();
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![call, status, visible, open_in_notion])
        .build(tauri::generate_context!())
        .expect("failed to start");
    app.run(|app, event| {
        if let RunEvent::Reopen { .. } = event
            && let Some(window) = app.get_webview_window("main")
        {
            let _ = window.show();
            let _ = window.set_focus();
        }
    });
}

fn sync(app: &AppHandle, dir: &Path, mut signals: UnboundedReceiver<Signal>) {
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(e) => return publish(app, Status::Failed { count: 0, reason: e.to_string() }),
    };
    runtime.block_on(async {
        loop {
            match start(dir) {
                Ok(engine) => {
                    let (mut status, mut changes) = (engine.status(), engine.changes());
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
                    return engine.run(signals).await;
                }
                Err(reason) => {
                    let count = Store::open(&dir.join("picu.db")).and_then(|s| s.pending()).unwrap_or(0);
                    publish(app, Status::Failed { count, reason });
                }
            }
            // The app keeps working locally; try again when the user asks to.
            loop {
                match signals.recv().await {
                    None => return,
                    Some(Signal::Retry) => break,
                    Some(_) => {}
                }
            }
        }
    });
}

fn start(dir: &Path) -> Result<Engine, String> {
    let path: PathBuf = dir.join("config.json");
    let config = std::fs::read_to_string(&path)
        .map_err(|_| format!("Database Notion belum diatur di {}", path.display()))?;
    let config: Value =
        serde_json::from_str(&config).map_err(|e| format!("config.json tidak terbaca: {e}"))?;
    let id = |key: &str| {
        config[key].as_str().map(String::from).ok_or_else(|| format!("config.json tidak memuat \"{key}\""))
    };
    let config = Config::new(picu_core::keychain::token()?, id("tasks")?, id("projects")?);
    let client = Client::new(config).map_err(|e| e.to_string())?;
    Engine::open(&dir.join("picu.db"), client, Timing::default()).map_err(|e| e.to_string())
}

fn publish(app: &AppHandle, status: Status) {
    *app.state::<Shell>().status.lock().unwrap_or_else(PoisonError::into_inner) = status.clone();
    let _ = app.emit("status", status);
}
