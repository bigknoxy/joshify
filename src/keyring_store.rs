//! OS keyring integration for secure credential storage
//!
//! Uses the native OS keyring service:
//! - Linux: Secret Service API (GNOME Keyring, KWallet)
//! - macOS: Keychain
//! - Windows: Windows Credential Manager
//!
//! Falls back to file-based storage if keyring is unavailable.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// Service name for keyring entries
const KEYRING_SERVICE: &str = "joshify";
/// Username for keyring entries (fixed since we have one user)
const KEYRING_USER: &str = "spotify_credentials";

/// Cached credentials
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecureCredentials {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: u64,
}

impl SecureCredentials {
    pub fn is_expired(&self) -> bool {
        crate::auth::is_expired_now(self.expires_at)
    }
}

/// A single-secret string store, so credential code can be tested without
/// touching the OS keyring.
pub trait CredentialStore {
    /// Read the stored value, or `None` when nothing is stored.
    fn get(&self) -> Result<Option<String>>;
    /// Replace the stored value.
    fn set(&self, value: &str) -> Result<()>;
    /// Remove the stored value; succeeds when nothing is stored.
    fn delete(&self) -> Result<()>;
}

/// Environment variable that disables the OS keyring when set to any value.
///
/// With `JOSHIFY_NO_KEYRING` set, [`is_keyring_available`] returns `false`,
/// reads behave as "no entry", and writes fail so callers use the file
/// fallback. CI and headless hosts set it so nothing touches a login store.
pub const NO_KEYRING_ENV: &str = "JOSHIFY_NO_KEYRING";

fn keyring_disabled() -> bool {
    std::env::var_os(NO_KEYRING_ENV).is_some()
}

/// The real OS keyring.
pub struct KeyringStore;

impl KeyringStore {
    fn entry() -> Result<keyring::Entry> {
        keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER).context("Failed to create keyring entry")
    }
}

impl CredentialStore for KeyringStore {
    fn get(&self) -> Result<Option<String>> {
        if keyring_disabled() {
            return Ok(None);
        }
        match Self::entry()?.get_password() {
            Ok(password) => Ok(Some(password)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => {
                tracing::warn!("Keyring error: {}", e);
                Ok(None)
            }
        }
    }

    fn set(&self, value: &str) -> Result<()> {
        if keyring_disabled() {
            anyhow::bail!("OS keyring disabled by {NO_KEYRING_ENV}");
        }
        Self::entry()?
            .set_password(value)
            .context("Failed to save credentials to keyring")
    }

    fn delete(&self) -> Result<()> {
        if keyring_disabled() {
            return Ok(());
        }
        match Self::entry()?.delete_password() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e).context("Failed to delete credentials from keyring"),
        }
    }
}

/// In-memory store for tests.
#[derive(Default)]
pub struct MemoryStore(std::sync::Mutex<Option<String>>);

impl MemoryStore {
    fn slot(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl CredentialStore for MemoryStore {
    fn get(&self) -> Result<Option<String>> {
        Ok(self.slot().clone())
    }

    fn set(&self, value: &str) -> Result<()> {
        *self.slot() = Some(value.to_string());
        Ok(())
    }

    fn delete(&self) -> Result<()> {
        *self.slot() = None;
        Ok(())
    }
}

/// Parse a stored credentials blob. A corrupt or wrongly shaped blob yields
/// `None` so callers can fall back to other storage; the blob is never logged.
pub fn parse_stored_credentials(json: &str) -> Option<SecureCredentials> {
    serde_json::from_str::<SecureCredentials>(json)
        .map_err(|e| {
            tracing::warn!("Ignoring corrupt keyring credentials: {e}");
        })
        .ok()
}

/// Load and parse credentials from any store.
pub fn get_credentials_from(store: &dyn CredentialStore) -> Result<Option<SecureCredentials>> {
    match store.get()? {
        Some(json) => Ok(parse_stored_credentials(&json)),
        None => Ok(None),
    }
}

/// Serialize and save credentials to any store.
pub fn set_credentials_to(store: &dyn CredentialStore, creds: &SecureCredentials) -> Result<()> {
    let json = serde_json::to_string(creds).context("Failed to serialize credentials")?;
    store.set(&json)
}

/// Get credentials from OS keyring
pub fn get_credentials_keyring() -> Result<Option<SecureCredentials>> {
    get_credentials_from(&KeyringStore)
}

/// Save credentials to OS keyring
pub fn set_credentials_keyring(creds: &SecureCredentials) -> Result<()> {
    set_credentials_to(&KeyringStore, creds)
}

/// Delete credentials from OS keyring
pub fn delete_credentials_keyring() -> Result<()> {
    KeyringStore.delete()
}

/// Check if keyring is available.
///
/// Always `false` when `JOSHIFY_NO_KEYRING` is set (see [`NO_KEYRING_ENV`]).
pub fn is_keyring_available() -> bool {
    if keyring_disabled() {
        return false;
    }
    match keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER) {
        Ok(entry) => matches!(entry.get_password(), Ok(_) | Err(keyring::Error::NoEntry)),
        Err(_) => false,
    }
}

/// Load credentials - tries keyring first, falls back to file
pub fn load_credentials_secure() -> Result<Option<SecureCredentials>> {
    // Try keyring first
    if let Some(creds) = get_credentials_keyring()? {
        return Ok(Some(creds));
    }

    // Fall back to file-based storage
    crate::auth::load_credentials().map(|opt| {
        opt.map(|c| SecureCredentials {
            access_token: c.access_token,
            refresh_token: c.refresh_token,
            expires_at: c.expires_at,
        })
    })
}

/// Save credentials - tries keyring first, falls back to file
pub fn save_credentials_secure(creds: &SecureCredentials) -> Result<()> {
    // Try keyring first
    if is_keyring_available() {
        match set_credentials_keyring(creds) {
            Ok(()) => {
                tracing::info!("Credentials saved to OS keyring");
                return Ok(());
            }
            Err(e) => {
                tracing::warn!("Keyring save failed: {}, falling back to file", e);
            }
        }
    }

    // Fall back to file-based storage
    crate::auth::save_credentials(&crate::auth::Credentials {
        access_token: creds.access_token.clone(),
        refresh_token: creds.refresh_token.clone(),
        expires_at: creds.expires_at,
    })
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> SecureCredentials {
        SecureCredentials {
            access_token: "a".to_string(),
            refresh_token: Some("r".to_string()),
            expires_at: 5,
        }
    }

    #[test]
    fn corrupt_blob_is_none_not_err() {
        let store = MemoryStore::default();
        store.set("{not json").unwrap();
        assert!(get_credentials_from(&store).unwrap().is_none());
    }

    #[test]
    fn blob_with_wrong_shape_is_none() {
        let store = MemoryStore::default();
        store.set("{\"foo\":1}").unwrap();
        assert!(get_credentials_from(&store).unwrap().is_none());
    }

    #[test]
    fn memory_store_roundtrip() {
        let store = MemoryStore::default();
        set_credentials_to(&store, &sample()).unwrap();
        let got = get_credentials_from(&store).unwrap().unwrap();
        assert_eq!(got.access_token, "a");
        assert_eq!(got.refresh_token.as_deref(), Some("r"));
        assert_eq!(got.expires_at, 5);
    }

    #[test]
    fn memory_store_empty_returns_none() {
        let store = MemoryStore::default();
        assert!(get_credentials_from(&store).unwrap().is_none());
    }

    #[test]
    fn memory_store_delete_clears() {
        let store = MemoryStore::default();
        set_credentials_to(&store, &sample()).unwrap();
        store.delete().unwrap();
        assert!(get_credentials_from(&store).unwrap().is_none());
    }

    #[test]
    #[serial_test::serial]
    fn no_keyring_env_disables_availability() {
        std::env::set_var(NO_KEYRING_ENV, "1");
        let available = is_keyring_available();
        let got = KeyringStore.get();
        let set = KeyringStore.set("x");
        std::env::remove_var(NO_KEYRING_ENV);
        assert!(!available);
        assert!(got.unwrap().is_none());
        assert!(set.is_err());
    }
}
