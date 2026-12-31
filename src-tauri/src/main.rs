//! Desktop shell: windows, menu bar, the command bridge, and a thread that runs the sync engine.

mod calendar;
mod config;
mod lectures;
mod login;
mod quick;
mod reminders;
mod todoist;

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use chrono::Local;
use lectures::Lectures;
use picu_core::{App, Client, Command, Config, Engine, Signal, Status, Store, Timing};
use serde_json::Value;
use tauri::menu::{HELP_SUBMENU_ID, Menu, MenuItem, MenuItemKind, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WebviewWindow, WindowEvent};
use todoist::Todoist;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

struct Shell {
    app: Mutex<App>,
    status: Mutex<Status>,
    signals: UnboundedSender<Signal>,
}

impl Shell {
    /// Tells the Notion engine. It only goes away when the process does.
    fn signal(&self, signal: Signal) {
        let _ = self.signals.send(signal);
    }
}

/// Runs on the main thread on purpose: commands stay in the order they were typed,
/// and each one takes a few milliseconds of SQLite at most.
#[tauri::command]
fn call(window: WebviewWindow, shell: State<Shell>, command: Command) -> Result<Value, String> {
    let (signal, lecture_signal) = (command.signal(), command.lecture_signal());
    let result = shell.app.lock().unwrap_or_else(PoisonError::into_inner).run(command);
    let result = result.map_err(|e| e.to_string())?;
    if let Some(signal) = signal {
        shell.signal(signal);
        window.state::<Todoist>().signal(signal);
    }
    if let Some(signal) = lecture_signal {
        window.state::<Lectures>().signal(signal);
    }
    if signal.or(lecture_signal).is_some() {
        refresh(window.app_handle());
        if window.label() == "quick" {
            let _ = window.emit_to("main", "changed", ());
        }
    }
    Ok(result)
}

/// Brings the menu bar, the notifications and the calendar in line with the store.
fn refresh(app: &AppHandle) {
    calendar::changed(app);
    // The lock must be gone before the tray call, which may wait for the main thread.
    let agenda = app.state::<Shell>().app.lock().unwrap_or_else(PoisonError::into_inner).agenda();
    // The next change tries again, and the task list itself reports store errors.
    let Ok(agenda) = agenda else { return };
    if let Some(tray) = app.tray_by_id("today") {
        let count = Some(agenda.today).filter(|n| *n > 0).map_or_else(String::new, |n| n.to_string());
        let _ = tray.set_title(Some(count));
        let _ = tray.set_tooltip(Some(format!("Picu: {} tugas hari ini", agenda.today)));
    }
    reminders::schedule(agenda.reminders);
}

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn tray(app: &AppHandle) -> tauri::Result<()> {
    let menu = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "add", "Tambah Tugas", true, None::<&str>)?,
            &MenuItem::with_id(app, "open", "Buka Picu", true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::quit(app, Some("Keluar dari Picu"))?,
        ],
    )?;
    TrayIconBuilder::with_id("today")
        .icon_templated(tauri::include_image!("icons/tray.png"))
        .menu(&menu)
        .build(app)?;
    Ok(())
}

#[tauri::command]
fn status(shell: State<Shell>) -> Status {
    shell.status.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

#[tauri::command]
fn visible(shell: State<Shell>, lectures: State<Lectures>, visible: bool) {
    shell.signal(Signal::Visible(visible));
    lectures.signal(Signal::Visible(visible));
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
/// About is the panel of macOS itself, filled from the bundle: version, build, copyright and `Credits.rtf`.
/// Settings goes where Mac apps have it, in the app menu below About.
/// Help, which is empty by default, opens the tutorial and the list of keyboard shortcuts.
fn menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::default(app)?;
    if let Some(MenuItemKind::Submenu(picu)) = menu.items()?.first() {
        picu.remove_at(0)?;
        picu.insert(&PredefinedMenuItem::about(app, Some("Tentang Picu"), None)?, 0)?;
        let settings = MenuItem::with_id(app, "settings", "Pengaturan…", true, Some("CmdOrCtrl+,"))?;
        picu.insert_items(&[&settings, &PredefinedMenuItem::separator(app)?], 2)?;
    }
    for item in menu.items()? {
        if let MenuItemKind::Submenu(edit) = item
            && edit.text()? == "Edit"
        {
            edit.remove_at(0)?;
            edit.insert(&MenuItem::with_id(app, "undo", "Undo", true, Some("CmdOrCtrl+Z"))?, 0)?;
        }
    }
    if let Some(MenuItemKind::Submenu(help)) = menu.get(HELP_SUBMENU_ID) {
        help.append(&MenuItem::with_id(app, "tutorial", "Tutorial", true, None::<&str>)?)?;
        help.append(&MenuItem::with_id(app, "keys", "Pintasan Keyboard", true, Some("CmdOrCtrl+/"))?)?;
    }
    Ok(menu)
}

/// Where the database and settings live. `PICU_DIR` points test runs somewhere else.
fn data_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    std::env::var_os("PICU_DIR").map_or_else(|| app.path().app_data_dir(), |dir| Ok(dir.into()))
}

fn main() {
    let hidden = std::env::args().any(|arg| arg == "--hidden");
    let app = tauri::Builder::default()
        .menu(menu)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "undo" => {
                let _ = app.emit("undo", ());
            }
            dialog @ ("settings" | "tutorial" | "keys") => {
                show(app);
                let _ = app.emit("dialog", dialog);
            }
            "add" => quick::toggle(app),
            "open" => show(app),
            _ => {}
        })
        .plugin(tauri_nspanel::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(move |app| {
            let dir = data_dir(app.handle())?;
            std::fs::create_dir_all(&dir)?;
            let store = Store::open(&dir.join("picu.db"))?;
            let (signals, receiver) = unbounded_channel();
            app.manage(Shell {
                app: Mutex::new(App::new(store)),
                status: Mutex::new(Status::Synced),
                signals,
            });
            quick::setup(app.handle(), &dir)?;
            tray(app.handle())?;
            reminders::setup(app.handle());
            // Before the first refresh, which already tells it about changes.
            calendar::setup(app.handle(), &dir)?;
            lectures::setup(app.handle(), &dir)?;
            refresh(app.handle());
            todoist::setup(app.handle(), &dir)?;
            let handle = app.handle().clone();
            if !hidden {
                show(app.handle());
            }
            std::thread::Builder::new().name("sync".into()).spawn(move || sync(&handle, &dir, receiver))?;
            Ok(())
        })
        .on_window_event(|window, event| match event {
            // Clicking elsewhere puts Quick Add away. The text stays for the next time.
            WindowEvent::Focused(false) if window.label() == "quick" => {
                quick::quick_hide(window.app_handle().clone());
            }
            WindowEvent::Focused(true) => {
                window.state::<Shell>().signal(Signal::Focused);
                window.state::<Todoist>().signal(Signal::Focused);
                window.state::<Lectures>().signal(Signal::Focused);
            }
            WindowEvent::CloseRequested { api, .. } => {
                // Like other Mac apps, closing the window keeps the app and its sync alive.
                api.prevent_close();
                let _ = window.hide();
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            call,
            calendar::calendar,
            status,
            visible,
            open_in_notion,
            lectures::lectures,
            lectures::clicked_lecture,
            login::login_item,
            quick::quick_hide,
            quick::quick_resize,
            quick::shortcut,
            todoist::todoist
        ])
        .build(tauri::generate_context!())
        .expect("failed to start");
    app.run(|app, event| {
        if let RunEvent::Reopen { .. } = event {
            show(app);
        }
    });
}

fn sync(app: &AppHandle, dir: &Path, mut signals: UnboundedReceiver<Signal>) {
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(e) => return publish(app, Status::Failed { count: 0, reason: e.to_string() }),
    };
    runtime.block_on(async {
        let handle = app.clone();
        tokio::spawn(async move {
            // Traveling to another time zone moves every local time, like a new day moves every date.
            let clock = || {
                let now = Local::now();
                (now.date_naive(), *now.offset())
            };
            let mut last = clock();
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                let now = clock();
                if std::mem::replace(&mut last, now) != now {
                    changed(&handle);
                }
            }
        });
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
                            changed(&handle);
                            handle.state::<Todoist>().signal(Signal::Changed);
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
            let count = Store::open(&dir.join("picu.db")).and_then(|s| s.pending()).unwrap_or(0);
            publish(app, Status::Failed { count, reason: reason.clone() });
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

/// The store changed from outside the UI, or a new day began.
fn changed(app: &AppHandle) {
    refresh(app);
    let _ = app.emit("changed", ());
}

fn publish(app: &AppHandle, status: Status) {
    *app.state::<Shell>().status.lock().unwrap_or_else(PoisonError::into_inner) = status.clone();
    let _ = app.emit("status", status);
}
