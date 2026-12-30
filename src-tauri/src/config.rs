//! `config.json`: the Notion database IDs, the Quick Add shortcut and the optional features.

use std::io::{Error, ErrorKind, Result};
use std::path::Path;

use serde_json::{Value, json};

/// The settings, empty if there is no file yet.
pub fn read(dir: &Path) -> Result<Value> {
    match std::fs::read(dir.join("config.json")) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(e),
    }
}

/// Replaces one setting and keeps everything else, also what this version does not know.
pub fn set(dir: &Path, key: &str, value: Value) -> Result<()> {
    let mut config = read(dir)?;
    let settings = config.as_object_mut().ok_or_else(|| Error::other("config.json bukan objek JSON"))?;
    settings.insert(key.into(), value);
    let path = dir.join("config.json");
    let new = path.with_extension("new");
    std::fs::write(&new, serde_json::to_vec_pretty(&config)?)?;
    std::fs::rename(new, path)
}

/// Name of what an optional feature writes to, kept under `key` in its block.
/// A trial on another data folder must never end up in the real one.
pub fn name(block: &Value, key: &str) -> String {
    let fallback = if std::env::var_os("PICU_DIR").is_some() { "Picu Uji" } else { "Picu" };
    block[key].as_str().map(str::trim).filter(|name| !name.is_empty()).unwrap_or(fallback).to_owned()
}

/// A feature is off without a block, and on with one unless it says otherwise.
pub fn enabled(block: &Value, key: &str) -> Option<String> {
    (block.is_object() && block["enabled"] != false).then(|| name(block, key))
}

/// The IDs of Lecture Logs and Course Offerings, or which of them is missing.
pub fn lectures(block: &Value) -> std::result::Result<(String, String), String> {
    let id = |key: &str| block[key].as_str().map(str::trim).filter(|id| !id.is_empty()).map(String::from);
    match (id("logs"), id("offerings")) {
        (Some(logs), Some(offerings)) => Ok((logs, offerings)),
        (logs, offerings) => {
            let missing =
                [("Lecture Logs (\"logs\")", logs), ("Course Offerings (\"offerings\")", offerings)];
            let missing: Vec<_> =
                missing.iter().filter(|(_, id)| id.is_none()).map(|(name, _)| *name).collect();
            Err(format!("Isi dulu ID {} di blok \"lectures\" pada config.json", missing.join(" dan ")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_one_setting_keeps_the_others() {
        let dir = std::env::temp_dir().join(format!("picu-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        set(&dir, "todoist", json!({ "project": "Picu Uji", "enabled": true })).unwrap();
        set(&dir, "tasks", "id".into()).unwrap();
        set(&dir, "shortcut", "Control+Alt+KeyP".into()).unwrap();
        let expected = json!({
            "todoist": { "project": "Picu Uji", "enabled": true }, "tasks": "id", "shortcut": "Control+Alt+KeyP",
        });
        assert_eq!(read(&dir).unwrap(), expected);

        std::fs::write(dir.join("config.json"), "{ rusak").unwrap();
        assert!(set(&dir, "shortcut", "x".into()).is_err());
        assert_eq!(std::fs::read(dir.join("config.json")).unwrap(), b"{ rusak");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn lectures_need_both_databases() {
        let ids = |block: Value| lectures(&block);
        assert_eq!(ids(json!({ "logs": "a", "offerings": "b" })), Ok(("a".into(), "b".into())));
        let missing = ids(json!({ "logs": "a", "offerings": " " })).unwrap_err();
        assert!(missing.contains("offerings") && !missing.contains("logs"), "{missing}");
        let missing = ids(Value::Null).unwrap_err();
        assert!(missing.contains("offerings") && missing.contains("logs"), "{missing}");
    }

    #[test]
    fn off_unless_the_block_is_there() {
        assert_eq!(enabled(&json!({})["todoist"], "project"), None);
        assert_eq!(enabled(&json!({ "project": "A" }), "project").as_deref(), Some("A"));
        assert_eq!(enabled(&json!({ "project": "A", "enabled": false }), "project"), None);
        assert!(enabled(&json!({ "name": " " }), "name").is_some_and(|name| name.starts_with("Picu")));
    }
}
