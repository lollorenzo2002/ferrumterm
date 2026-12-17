//! FerrumTerm library crate.
//!
//! Public interface for integration tests and future library consumers.

#![allow(dead_code)]

mod cli;
mod connection;
mod error;
mod productivity;
mod pty;
mod security;
mod terminal;
mod ui;
mod updater;

pub use connection::{ConnectionManager, ConnectionType, SavedConnection};
pub use pty::{new_pty_session, PtySession};
pub use security::{Keychain, SecurityError, Vault, VaultEntry};
pub use terminal::{Cell, Grid, Terminal};
pub use ui::run;
pub use updater::{is_newer_version, AutoUpdater, GitHubRelease, CURRENT_VERSION};
