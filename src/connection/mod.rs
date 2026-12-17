//! Connection managers (Step 3.x).
//!
//! SSH, Telnet, Serial, and tmux connection support.
//! Each connection type implements the `PtySession` trait for
//! integration with the terminal emulation core.

#![allow(dead_code, unused_imports)]

mod error;
mod manager;
mod ssh;
mod telnet;

#[cfg(feature = "serial")]
mod serial;

#[allow(dead_code)]
pub use error::ConnectionError;
#[allow(dead_code)]
pub use manager::{ConnectionManager, ConnectionState, ConnectionType, SavedConnection};
#[allow(dead_code)]
pub use ssh::SshConnection;
#[allow(dead_code)]
pub use telnet::TelnetConnection;

#[cfg(feature = "serial")]
#[allow(dead_code)]
pub use serial::SerialConnection;
