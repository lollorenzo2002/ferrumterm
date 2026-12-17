//! Security error types.

#![allow(dead_code)]

use thiserror::Error;

#[derive(Error, Debug)]
pub enum SecurityError {
    #[error("keychain error: {0}")]
    Keychain(String),

    #[error("vault error: {0}")]
    Vault(String),

    #[error("encryption error: {0}")]
    Encryption(String),

    #[error("decryption error: {0}")]
    Decryption(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("already exists: {0}")]
    AlreadyExists(String),

    #[error("invalid master key")]
    InvalidMasterKey,

    #[error("vault locked")]
    VaultLocked,

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}
