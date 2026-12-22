//! The Quick Add panel: loaded once, hidden, and shown over any app without activating Picu,
//! so the app the user came from keeps its place and gets the keyboard back.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use objc2::MainThreadMarker;
use objc2_app_kit::{NSPanel, NSScreen};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use serde_json::{Value, json};
use tauri::utils::config::BackgroundThrottlingPolicy;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, State, WebviewUrl};
use tauri_nspanel::{CollectionBehavior, ManagerExt, PanelBuilder, PanelLevel, StyleMask};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

const WIDTH: f64 = 600.0;

/// The macro brings its own imports, hence the module.
mod panel {
    tauri_nspanel::tauri_panel! {
        panel!(QuickPanel { config: { can_become_key_window: true, is_floating_panel: true } })
    }
}

/// The shortcut in use, or why there is none.
pub struct Keys(Mutex<Result<Shortcut, String>>);

pub fn setup(app: &AppHandle, dir: &Path) -> tauri::Result<()> {
    let panel = PanelBuilder::<_, panel::QuickPanel>::new(app, "quick")
        .url(WebviewUrl::App("index.html#quick".into()))
        .title("Tambah task")
        .size(LogicalSize::new(WIDTH, 80.0).into())
        .level(PanelLevel::ModalPanel)
        .style_mask(StyleMask::empty().nonactivating_panel())
        .collection_behavior(CollectionBehavior::new().can_join_all_spaces().full_screen_auxiliary())
        .hides_on_deactivate(false)
        .has_shadow(true)
        .transparent(true)
        .corner_radius(10.0)
        .with_window(|window| {
            window
                .decorations(false)
                .visible(false)
                .focused(false)
                .background_throttling(BackgroundThrottlingPolicy::Disabled)
        })
        .build()?;
    if let Some(layer) = panel.content_view().layer() {
        layer.setMasksToBounds(true);
    }
    let keys = saved(dir).and_then(|keys| register(app, keys).map(|()| keys));
    app.manage(Keys(Mutex::new(keys)));
    Ok(())
}

pub fn toggle(app: &AppHandle) {
    let Ok(panel) = app.get_webview_panel("quick") else { return };
    if panel.is_visible() {
        return panel.hide();
    }
    place(panel.as_panel(), panel.as_panel().frame().size);
    panel.show_and_make_key();
    let _ = app.emit_to("quick", "quick", chrono::Local::now().date_naive());
}

/// Centered in the upper part of the screen that has the keyboard. Growing keeps the top edge.
fn place(panel: &NSPanel, size: NSSize) {
    let Some(screen) = MainThreadMarker::new().and_then(NSScreen::mainScreen) else { return };
    let area = screen.visibleFrame();
    let top = area.origin.y + area.size.height * 0.78;
    let left = area.origin.x + (area.size.width - size.width) / 2.0;
    panel.setFrame_display(NSRect::new(NSPoint::new(left, top - size.height), size), true);
}

#[tauri::command]
pub fn quick_hide(app: AppHandle) {
    if let Ok(panel) = app.get_webview_panel("quick") {
        panel.hide();
    }
}

#[tauri::command]
pub fn quick_resize(app: AppHandle, height: f64) {
    if let Ok(panel) = app.get_webview_panel("quick") {
        place(panel.as_panel(), NSSize::new(WIDTH, height.clamp(40.0, 600.0)));
    }
}

/// The shortcut in readable form, after changing it if `keys` is given.
#[tauri::command]
pub fn shortcut(app: AppHandle, state: State<Keys>, keys: Option<String>) -> Result<String, String> {
    let mut current = state.0.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(keys) = keys {
        let new: Shortcut = keys.parse().map_err(|_| format!("Kombinasi {keys} tidak didukung"))?;
        if current.as_ref() != Ok(&new) {
            register(&app, new)?;
            if let Ok(old) = &*current {
                let _ = app.global_shortcut().unregister(*old);
            }
            *current = Ok(new);
            let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
            save(&dir, &keys).map_err(|e| format!("Pintasan aktif, tetapi tidak tersimpan: {e}"))?;
        }
    }
    current.as_ref().map(readable).map_err(Clone::clone)
}

fn register(app: &AppHandle, keys: Shortcut) -> Result<(), String> {
    app.global_shortcut()
        .on_shortcut(keys, |app, _, event| {
            if event.state == ShortcutState::Pressed {
                toggle(app);
            }
        })
        .map_err(|_| format!("Pintasan {} dipakai aplikasi lain. Pilih yang lain.", readable(&keys)))
}

fn saved(dir: &Path) -> Result<Shortcut, String> {
    let config = std::fs::read(dir.join("config.json")).unwrap_or_default();
    let config: Value = serde_json::from_slice(&config).unwrap_or_default();
    let keys = config["shortcut"].as_str().unwrap_or("Control+Alt+Space");
    keys.parse().map_err(|_| format!("Pintasan {keys} di config.json tidak dikenali"))
}

fn save(dir: &Path, keys: &str) -> std::io::Result<()> {
    let path = dir.join("config.json");
    let mut config: Value = match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(e) => return Err(e),
    };
    config["shortcut"] = keys.into();
    let new = path.with_extension("new");
    std::fs::write(&new, serde_json::to_vec_pretty(&config)?)?;
    std::fs::rename(new, path)
}

fn readable(keys: &Shortcut) -> String {
    let held =
        [(Modifiers::CONTROL, '⌃'), (Modifiers::ALT, '⌥'), (Modifiers::SHIFT, '⇧'), (Modifiers::SUPER, '⌘')];
    let mut text: String = held.iter().filter(|(m, _)| keys.mods.contains(*m)).map(|(_, c)| c).collect();
    let key = if keys.key == Code::Space { "Spasi".into() } else { keys.key.to_string() };
    text.push_str(key.trim_start_matches("Key").trim_start_matches("Digit"));
    text
}
