//! The user's own provider keys (§1002): set, asked after and forgotten,
//! never read back out of this crate. Kept in the platform's credential
//! store (the macOS keychain, Windows' Credential Manager, the Secret
//! Service on Linux) under `greycard-map`, one entry a provider. Where
//! there is no store, a key is kept for this run only, and the caller
//! is told so. `GREYCARD_MAP_KEY_<PROVIDER>` in the environment stands
//! in for a kept key, for a run that should touch no store.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use keyring_core::{CredentialStore, Entry};

use crate::common::{Error, Result};
use crate::secret::Secret;

const SERVICE: &str = "greycard-map";

/// Where a key set went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// The platform's credential store: it is there next run.
    Store,
    /// Memory: gone when the window closes.
    Session,
}

/// The keys, in a credential store or, without one, in memory.
pub struct Keys {
    store: Option<Arc<CredentialStore>>,
    session: Mutex<HashMap<String, Secret>>,
}

impl Keys {
    /// The platform's store, or memory alone when it has none.
    pub fn system() -> Keys {
        let store = native();
        if store.is_none() {
            tracing::info!("map keys: no credential store; a key lasts this run only");
        }
        Keys {
            store,
            session: Mutex::default(),
        }
    }

    /// A store of this process alone: for tests, which never touch the
    /// user's credentials.
    pub fn in_memory() -> Keys {
        let store: Option<Arc<CredentialStore>> = keyring_core::mock::Store::new()
            .ok()
            .map(|s| s as Arc<CredentialStore>);
        Keys {
            store,
            session: Mutex::default(),
        }
    }

    /// No store at all: every key for this run only.
    pub fn session_only() -> Keys {
        Keys {
            store: None,
            session: Mutex::default(),
        }
    }

    fn entry(&self, provider: &str) -> Option<Entry> {
        let store = self.store.as_ref()?;
        Entry::new_in_store(store, SERVICE, provider).ok()
    }

    /// `key` kept for `provider`, in place of any before.
    pub fn set(&self, provider: &str, key: &Secret) -> Result<Kept> {
        if let Some(entry) = self.entry(provider) {
            match entry.set_password(key.expose()) {
                Ok(()) => {
                    self.session_mut(|s| s.remove(provider));
                    return Ok(Kept::Store);
                }
                Err(e) => tracing::warn!("map keys: the credential store refused: {e}"),
            }
        }
        self.session_mut(|s| s.insert(provider.to_string(), key.clone()));
        Ok(Kept::Session)
    }

    /// Whether a key is kept for `provider`.
    /// Whether a key saved now is there next run: the platform has a
    /// credential store.
    pub fn has_store(&self) -> bool {
        self.store.is_some()
    }

    pub fn has(&self, provider: &str) -> bool {
        self.get(provider).is_some()
    }

    /// Where `provider`'s key is kept, `None` for nowhere. A key from the
    /// environment counts as this run's.
    pub fn kept_in(&self, provider: &str) -> Option<Kept> {
        let in_session = self
            .session
            .lock()
            .ok()
            .is_some_and(|s| s.contains_key(provider));
        if in_session {
            return Some(Kept::Session);
        }
        let mut typed = self.entry(provider).and_then(|e| e.get_password().ok());
        let stored = typed.as_ref().is_some_and(|t| !t.trim().is_empty());
        if let Some(t) = typed.as_mut() {
            zeroize::Zeroize::zeroize(t);
        }
        if stored {
            return Some(Kept::Store);
        }
        self.get(provider).map(|_| Kept::Session)
    }

    /// `provider`'s key, for [`crate::check_key`] alone: a caller can
    /// pass it on but not read it.
    pub fn get_for_check(&self, provider: &str) -> Option<Secret> {
        self.get(provider)
    }

    /// `provider`'s key let go of, wherever it was kept.
    pub fn forget(&self, provider: &str) -> Result<()> {
        self.session_mut(|s| s.remove(provider));
        if let Some(entry) = self.entry(provider) {
            match entry.delete_credential() {
                Ok(()) | Err(keyring_core::Error::NoEntry) => {}
                Err(e) => return Err(Error(format!("the credential store: {e}"))),
            }
        }
        Ok(())
    }

    /// `provider`'s key: the environment's, else the session's, else the
    /// store's. Only this crate reads it, to put it on a request.
    pub(crate) fn get(&self, provider: &str) -> Option<Secret> {
        let var = format!("GREYCARD_MAP_KEY_{}", provider.to_ascii_uppercase());
        if let Some(key) = std::env::var(var).ok().and_then(|k| Secret::new(&k)) {
            return Some(key);
        }
        if let Some(key) = self
            .session
            .lock()
            .ok()
            .and_then(|s| s.get(provider).cloned())
        {
            return Some(key);
        }
        let mut typed = self.entry(provider)?.get_password().ok()?;
        let key = Secret::new(&typed);
        zeroize::Zeroize::zeroize(&mut typed);
        key
    }

    fn session_mut<T>(&self, f: impl FnOnce(&mut HashMap<String, Secret>) -> T) -> Option<T> {
        self.session.lock().ok().map(|mut s| f(&mut s))
    }
}

#[cfg(target_os = "macos")]
fn native() -> Option<Arc<CredentialStore>> {
    apple_native_keyring_store::keychain::Store::new()
        .ok()
        .map(|s| s as Arc<CredentialStore>)
}

#[cfg(target_os = "windows")]
fn native() -> Option<Arc<CredentialStore>> {
    windows_native_keyring_store::Store::new()
        .ok()
        .map(|s| s as Arc<CredentialStore>)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn native() -> Option<Arc<CredentialStore>> {
    zbus_secret_service_keyring_store::Store::new()
        .ok()
        .map(|s| s as Arc<CredentialStore>)
}

#[cfg(not(any(unix, target_os = "windows")))]
fn native() -> Option<Arc<CredentialStore>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_kept_asked_after_and_forgotten() {
        let keys = Keys::in_memory();
        assert!(!keys.has("maptiler"));
        let key = Secret::new("abc").unwrap();
        assert_eq!(keys.set("maptiler", &key).unwrap(), Kept::Store);
        assert!(keys.has("maptiler"));
        assert!(!keys.has("maptiler_usage"), "one entry a provider");
        assert_eq!(keys.get("maptiler").unwrap().expose(), "abc");
        keys.forget("maptiler").unwrap();
        assert!(!keys.has("maptiler"));
        keys.forget("maptiler").unwrap();
    }

    #[test]
    fn with_no_store_a_key_lasts_the_run() {
        let keys = Keys::session_only();
        let key = Secret::new("abc").unwrap();
        assert_eq!(keys.set("maptiler", &key).unwrap(), Kept::Session);
        assert!(keys.has("maptiler"));
        keys.forget("maptiler").unwrap();
        assert!(!keys.has("maptiler"));
    }
}
