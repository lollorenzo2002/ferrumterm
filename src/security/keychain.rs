//! OS keychain integration (Step 4.1).
//!
//! Provides a unified interface to the OS secret storage:
//! - Linux: Secret Service API (D-Bus)
//! - Windows: Credential Manager
//! - macOS: Keychain (via keyring crate)

#![allow(dead_code)]

use crate::security::error::SecurityError;
use keyring::Entry;
use std::sync::Arc;
use zeroize::Zeroizing;

/// Service name used for all keyring entries.
const SERVICE_NAME: &str = "ferrumterm";

/// Keychain interface for storing and retrieving secrets.
#[derive(Clone, Debug)]
pub struct Keychain {
    entry: Arc<Entry>,
}

impl Keychain {
    /// Create a new keychain instance for the given user/credential.
    pub fn new(user: &str) -> Self {
        Self {
            entry: Arc::new(Entry::new(SERVICE_NAME, user)),
        }
    }

    /// Store a secret in the OS keychain.
    pub fn set_secret(&self, secret: &[u8]) -> Result<(), SecurityError> {
        let secret_str = String::from_utf8(secret.to_vec())
            .map_err(|e| SecurityError::Keychain(e.to_string()))?;
        self.entry
            .set_password(&secret_str)
            .map_err(|e| SecurityError::Keychain(e.to_string()))?;
        Ok(())
    }

    /// Retrieve a secret from the OS keychain.
    pub fn get_secret(&self) -> Result<Zeroizing<Vec<u8>>, SecurityError> {
        let secret_str = self
            .entry
            .get_password()
            .map_err(|e| SecurityError::Keychain(e.to_string()))?;
        Ok(Zeroizing::new(secret_str.into_bytes()))
    }

    /// Delete a secret from the OS keychain.
    pub fn delete_secret(&self) -> Result<(), SecurityError> {
        self.entry
            .delete_password()
            .map_err(|e| SecurityError::Keychain(e.to_string()))
    }

    /// Check if a secret exists in the keychain.
    pub fn secret_exists(&self) -> bool {
        self.entry.get_password().is_ok()
    }

    /// Store the vault master key in the keychain.
    pub fn store_master_key(&self, master_key: &[u8]) -> Result<(), SecurityError> {
        self.set_secret(master_key)
    }

    /// Retrieve the vault master key from the keychain.
    pub fn get_master_key(&self) -> Result<Zeroizing<Vec<u8>>, SecurityError> {
        self.get_secret()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_keychain_create() {
        let keychain = Keychain::new("test-user");
        assert!(!keychain.secret_exists());
    }

    #[test]
    fn test_keychain_set_get_delete() {
        let keychain = Keychain::new("test-user-set-get");
        let secret = b"test-secret-value";

        // Initially no secret (keychain may not be available in CI/sandbox)
        if !keychain.secret_exists() {
            // Try to set - may fail if keychain backend is unavailable
            match keychain.set_secret(secret) {
                Ok(()) => {
                    assert!(keychain.secret_exists());
                    let retrieved = keychain.get_secret().unwrap();
                    assert_eq!(&*retrieved, secret);
                    keychain.delete_secret().unwrap();
                    assert!(!keychain.secret_exists());
                }
                Err(_) => {
                    // Keychain backend not available in this environment
                    // (e.g., no D-Bus/Secret Service in CI sandbox)
                }
            }
        }
    }
}
