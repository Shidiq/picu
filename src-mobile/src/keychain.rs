//! The Notion token in the Keychain of this device, or on Android encrypted by its Keystore.

#[cfg(target_os = "ios")]
mod item {
    use security_framework::passwords::{
        delete_generic_password, get_generic_password, set_generic_password,
    };

    const SERVICE: &str = "picu-notion";
    const ACCOUNT: &str = "notion";

    pub fn token() -> Result<String, String> {
        let bytes = get_generic_password(SERVICE, ACCOUNT)
            .map_err(|e| format!("Token Notion tidak terbaca dari Keychain: {e}"))?;
        String::from_utf8(bytes).map_err(|_| "Token Notion di Keychain tidak terbaca".into())
    }

    pub fn save(token: &str) -> Result<(), String> {
        set_generic_password(SERVICE, ACCOUNT, token.as_bytes())
            .map_err(|e| format!("Token tidak bisa disimpan di Keychain: {e}"))
    }

    pub fn forget() {
        let _ = delete_generic_password(SERVICE, ACCOUNT);
    }
}

#[cfg(target_os = "android")]
use crate::device as item;

/// So that the workspace still builds on a Mac, where this shell never runs.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod item {
    pub fn token() -> Result<String, String> {
        Err("Hanya untuk ponsel dan tablet".into())
    }

    pub fn save(_token: &str) -> Result<(), String> {
        Err("Hanya untuk ponsel dan tablet".into())
    }

    pub fn forget() {}
}

pub use item::{forget, save, token};
