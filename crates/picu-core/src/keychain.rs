//! Reads the Notion token from the macOS Keychain.

use std::process::Command;

/// shortcut: goes through Apple's `security` tool, so any program run by this user could ask it for
/// the token too. An item of our own would prompt after every build: without an Apple-issued
/// certificate the login keychain ties items to one exact binary. Switch once there is one.
pub fn token() -> Result<String, String> {
    let out = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-s", "picu-notion", "-a", "notion", "-w"])
        .output()
        .map_err(|e| format!("Keychain tidak bisa dibaca: {e}"))?;
    if !out.status.success() {
        return Err("Token Notion belum ada di Keychain".into());
    }
    String::from_utf8(out.stdout)
        .map(|token| token.trim().to_owned())
        .map_err(|_| "Token di Keychain tidak terbaca".into())
}
