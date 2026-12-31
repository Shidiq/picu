//! What only Kotlin can do on Android: `DevicePlugin` in `gen/android`.

use std::sync::OnceLock;

use serde_json::{Value, json};
use tauri::Wry;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};

static DEVICE: OnceLock<PluginHandle<Wry>> = OnceLock::new();

pub fn init() -> TauriPlugin<Wry> {
    Builder::new("device")
        .setup(|_, api| {
            let _ = DEVICE.set(api.register_android_plugin("id.picu.android.trial", "DevicePlugin")?);
            Ok(())
        })
        .build()
}

fn run(command: &str, payload: Value) -> Result<Value, String> {
    let device = DEVICE.get().ok_or("Android belum siap")?;
    device.run_mobile_plugin(command, payload).map_err(|e| e.to_string())
}

pub fn token() -> Result<String, String> {
    let answer = run("token", json!({}))?;
    answer["token"].as_str().map(String::from).ok_or_else(|| "Token Notion belum disimpan".into())
}

pub fn save(token: &str) -> Result<(), String> {
    run("save", json!({ "text": token })).map(drop)
}

pub fn forget() {
    let _ = run("forget", json!({}));
}

pub fn open(url: &str) -> Result<(), String> {
    run("open", json!({ "text": url })).map(drop)
}
