//! Reads the Notion token from the macOS Keychain.

use std::process::Command;

/// shortcut: goes through Apple's `security` tool so unsigned development builds never prompt;
/// switch to the `keyring` crate once builds carry a stable signing identity (phase 4).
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
