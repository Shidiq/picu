//! Reads the API tokens from the macOS Keychain.

use std::process::Command;

pub fn token() -> Result<String, String> {
    read("picu-notion", "notion", "Notion")
}

pub fn todoist_token() -> Result<String, String> {
    read("picu-todoist", "todoist", "Todoist")
}

/// shortcut: goes through Apple's `security` tool, so any program run by this user could ask it for
/// the token too. An item of our own would prompt after every build: without an Apple-issued
/// certificate the login keychain ties items to one exact binary. Switch once there is one.
fn read(service: &str, account: &str, name: &str) -> Result<String, String> {
    let out = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-s", service, "-a", account, "-w"])
        .output()
        .map_err(|e| format!("Keychain tidak bisa dibaca: {e}"))?;
    if !out.status.success() {
        return Err(format!("Token {name} belum ada di Keychain"));
    }
    String::from_utf8(out.stdout)
        .map(|token| token.trim().to_owned())
        .map_err(|_| format!("Token {name} di Keychain tidak terbaca"))
}
