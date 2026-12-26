//! `config.json`: the Notion database IDs, the Quick Add shortcut and the Todoist project.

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
}
