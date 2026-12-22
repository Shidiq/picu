//! Opening Picu at login, through a launch agent that starts it in the menu bar only.

use std::path::PathBuf;

use tauri::{AppHandle, Manager};

const LABEL: &str = "id.picu.desktop.login";

/// Whether Picu opens at login, after changing it if `on` is given.
#[tauri::command]
pub fn login_item(app: AppHandle, on: Option<bool>) -> Result<bool, String> {
    let agents = app.path().home_dir().map_err(|e| e.to_string())?.join("Library/LaunchAgents");
    let file = agents.join(format!("{LABEL}.plist"));
    match on {
        Some(true) => {
            let written =
                std::fs::create_dir_all(&agents).and_then(|()| std::fs::write(&file, agent(&bundle()?)));
            written.map_err(|e| format!("Pengaturan login tidak tersimpan: {e}"))?;
        }
        Some(false) if file.exists() => {
            std::fs::remove_file(&file).map_err(|e| format!("Pengaturan login tidak terhapus: {e}"))?;
        }
        _ => {}
    }
    Ok(file.exists())
}

/// The installed app. A copy in a build folder would stop working at the next cleanup.
fn bundle() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let app = exe.ancestors().nth(3).filter(|app| app.starts_with("/Applications"));
    app.map(PathBuf::from).ok_or_else(|| std::io::Error::other("Picu harus dipasang di /Applications dulu"))
}

/// `open` rather than the program itself: it never starts a second copy.
fn agent(bundle: &std::path::Path) -> String {
    let path = bundle.display().to_string().replace('&', "&amp;").replace('<', "&lt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>{LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>/usr/bin/open</string><string>-g</string><string>{path}</string>
        <string>--args</string><string>--hidden</string>
    </array>
    <key>RunAtLoad</key><true/>
</dict>
</plist>
"#
    )
}
