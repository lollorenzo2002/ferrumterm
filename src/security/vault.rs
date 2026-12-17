//! Encrypted vault (Step 4.2).
//!
//! AES-GCM symmetric encryption for SSH private keys, connection passwords,
//! and other sensitive data.
//!
//! The vault stores encrypted entries keyed by entry ID. Each entry is
//! encrypted with a per-entry nonce using a master key derived from
//! the OS keychain or a user passphrase.

#![allow(dead_code)]

use crate::security::error::SecurityError;
use aes_gcm::{aead::Aead, Aes256Gcm, Key, KeyInit, Nonce};
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use zeroize::Zeroizing;

/// Size of a nonce for AES-GCM (12 bytes = 96 bits).
const NONCE_SIZE: usize = 12;

/// Size of the master key (32 bytes = 256 bits).
const KEY_SIZE: usize = 32;

/// A single encrypted vault entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultEntry {
    pub id: String,
    pub nonce: Vec<u8>,
    pub ciphertext: Vec<u8>,
}

/// The encrypted vault. Stores entries in memory, serialized to disk.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vault {
    entries: HashMap<String, VaultEntry>,
}

impl Vault {
    /// Create a new empty vault.
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    /// Encrypt a plaintext value and store it as an entry.
    pub fn encrypt_entry(
        &mut self,
        id: &str,
        plaintext: &[u8],
        master_key: &[u8],
    ) -> Result<(), SecurityError> {
        let key = Key::<Aes256Gcm>::from_slice(master_key);
        let cipher = Aes256Gcm::new(key);

        // Generate a random nonce.
        let mut nonce_bytes = [0u8; NONCE_SIZE];
        OsRng.fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);

        let ciphertext = cipher
            .encrypt(nonce, plaintext)
            .map_err(|e| SecurityError::Encryption(e.to_string()))?;

        self.entries.insert(
            id.to_string(),
            VaultEntry {
                id: id.to_string(),
                nonce: nonce_bytes.to_vec(),
                ciphertext,
            },
        );
        Ok(())
    }

    /// Decrypt and retrieve an entry by ID.
    pub fn decrypt_entry(
        &self,
        id: &str,
        master_key: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, SecurityError> {
        let entry = self
            .entries
            .get(id)
            .ok_or_else(|| SecurityError::NotFound(id.to_string()))?;

        let key = Key::<Aes256Gcm>::from_slice(master_key);
        let cipher = Aes256Gcm::new(key);
        let nonce = Nonce::from_slice(&entry.nonce);

        let plaintext = cipher
            .decrypt(nonce, entry.ciphertext.as_slice())
            .map_err(|e| SecurityError::Decryption(e.to_string()))?;

        Ok(Zeroizing::new(plaintext))
    }

    /// Remove an entry by ID.
    pub fn remove_entry(&mut self, id: &str) -> Option<VaultEntry> {
        self.entries.remove(id)
    }

    /// List all entry IDs in the vault.
    pub fn list_entries(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.entries.keys().cloned().collect();
        ids.sort();
        ids
    }

    /// Check if an entry exists.
    pub fn contains(&self, id: &str) -> bool {
        self.entries.contains_key(id)
    }

    /// Serialize the vault to JSON (encrypted entries only).
    pub fn to_json(&self) -> Result<String, SecurityError> {
        serde_json::to_string(&self.entries).map_err(SecurityError::Serialization)
    }

    /// Deserialize the vault from JSON.
    pub fn from_json(json: &str) -> Result<Self, SecurityError> {
        let entries: HashMap<String, VaultEntry> =
            serde_json::from_str(json).map_err(SecurityError::Serialization)?;
        Ok(Self { entries })
    }

    /// Number of entries in the vault.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the vault is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Default for Vault {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vault_encrypt_decrypt() {
        let mut vault = Vault::new();
        let master_key = [0x42u8; KEY_SIZE];
        let plaintext = b"my-secret-password";

        vault
            .encrypt_entry("my-key", plaintext, &master_key)
            .unwrap();
        assert!(vault.contains("my-key"));
        assert_eq!(vault.len(), 1);

        let decrypted = vault.decrypt_entry("my-key", &master_key).unwrap();
        assert_eq!(&*decrypted, plaintext);

        // Wrong key should fail
        let wrong_key = [0x00u8; KEY_SIZE];
        assert!(vault.decrypt_entry("my-key", &wrong_key).is_err());
    }

    #[test]
    fn test_vault_roundtrip_json() {
        let mut vault = Vault::new();
        let master_key = [0x24u8; KEY_SIZE];
        vault.encrypt_entry("key1", b"value1", &master_key).unwrap();
        vault.encrypt_entry("key2", b"value2", &master_key).unwrap();

        let json = vault.to_json().unwrap();
        let restored = Vault::from_json(&json).unwrap();
        assert_eq!(restored.len(), 2);
        assert!(restored.contains("key1"));
        assert!(restored.contains("key2"));

        let decrypted = restored.decrypt_entry("key1", &master_key).unwrap();
        assert_eq!(&*decrypted, b"value1");
    }

    #[test]
    fn test_vault_remove() {
        let mut vault = Vault::new();
        let master_key = [0x11u8; KEY_SIZE];
        vault.encrypt_entry("temp", b"data", &master_key).unwrap();
        assert_eq!(vault.len(), 1);

        vault.remove_entry("temp");
        assert_eq!(vault.len(), 0);
        assert!(!vault.contains("temp"));
    }
}
