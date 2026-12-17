//! Security module (Step 4.x).
//!
//! Secret storage and encrypted vault for SSH private keys, connection
//! passwords, and other sensitive data.
//!
//! - Step 4.1: OS keychain integration via `keyring` crate
//! - Step 4.2: Encrypted vault (AES-GCM symmetric encryption)
//! - Step 4.3: SSH agent integration (placeholder for Phase 5)
//! - Step 4.4: Portable data mode on Windows

#![allow(dead_code, unused_imports)]

mod error;
mod keychain;
mod vault;

pub use error::SecurityError;
pub use keychain::Keychain;
pub use vault::{Vault, VaultEntry};
