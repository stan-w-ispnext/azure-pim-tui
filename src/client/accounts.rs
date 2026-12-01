//! Accounts the user has signed in with, so they can switch between them
//! without signing in again. Each account's tokens live in
//! `accounts/<object id>.<kind>.json`; `accounts.json` lists the accounts and
//! which one is in use.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tracing::warn;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedAccount {
    /// Entra object ID (`oid` claim).
    pub oid: String,
    /// UPN shown in the UI and passed as `login_hint`.
    pub upn: String,
    pub tenant_id: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct AccountStore {
    /// Object ID of the account to use on startup.
    pub current: Option<String>,
    #[serde(default)]
    pub accounts: Vec<SavedAccount>,
}

/// Token kinds stored per account.
pub const TOKEN_KINDS: &[&str] = &["arm", "graph"];

/// Token caches written by versions before saved accounts existed.
const LEGACY_CACHE_FILES: &[&str] = &["arm_token.json", "graph_token.json"];

pub fn data_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("azure-pim-tui")
}

pub fn accounts_dir() -> PathBuf {
    data_dir().join("accounts")
}

/// Where `kind` tokens for the account with object ID `oid` are cached.
pub fn token_path(oid: &str, kind: &str) -> PathBuf {
    // Object IDs are GUIDs; strip anything else so a crafted value can't
    // escape the directory.
    let safe: String = oid
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    accounts_dir().join(format!("{safe}.{kind}.json"))
}

fn index_path() -> PathBuf {
    data_dir().join("accounts.json")
}

fn remove_file(path: &PathBuf) {
    if path.exists() {
        if let Err(e) = std::fs::remove_file(path) {
            warn!("Failed to remove {}: {e}", path.display());
        }
    }
}

/// Deletes token caches from older versions, which weren't tied to an account.
pub fn remove_legacy_caches() {
    for file in LEGACY_CACHE_FILES {
        remove_file(&data_dir().join(file));
    }
}

impl AccountStore {
    pub fn load() -> Self {
        std::fs::read_to_string(index_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save(&self) {
        let path = index_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match serde_json::to_string_pretty(self) {
            Ok(content) => {
                if let Err(e) = std::fs::write(&path, content) {
                    warn!("Failed to save {}: {e}", path.display());
                }
            }
            Err(e) => warn!("Failed to serialize accounts: {e}"),
        }
    }

    pub fn get(&self, oid: &str) -> Option<&SavedAccount> {
        self.accounts.iter().find(|a| a.oid == oid)
    }

    pub fn current_account(&self) -> Option<&SavedAccount> {
        self.current.as_deref().and_then(|oid| self.get(oid))
    }

    /// Records `account` as signed in and makes it the current one.
    pub fn remember(account: SavedAccount) {
        let mut store = Self::load();
        store.current = Some(account.oid.clone());
        match store.accounts.iter_mut().find(|a| a.oid == account.oid) {
            Some(existing) => *existing = account,
            None => store.accounts.push(account),
        }
        store.save();
    }

    /// Forgets the account and deletes its cached tokens.
    pub fn forget(oid: &str) {
        let mut store = Self::load();
        store.accounts.retain(|a| a.oid != oid);
        if store.current.as_deref() == Some(oid) {
            store.current = None;
        }
        store.save();
        for kind in TOKEN_KINDS {
            remove_file(&token_path(oid, kind));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_path_cannot_escape_accounts_dir() {
        let path = token_path("../../etc/passwd", "arm");
        assert_eq!(path.parent(), Some(accounts_dir().as_path()));
    }
}
