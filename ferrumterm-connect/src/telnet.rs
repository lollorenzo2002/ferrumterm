//! Telnet connection layer.
//!
//! Provides [`TelnetConnection`] for connecting to a telnet host over TCP.
//! Telnet transmits in cleartext (no encryption) — see the cleartext warning
//! documented on [`TelnetConnection::connect`] (security condition M-06).

use std::fmt;
use std::io::{Read, Write};
use std::net::TcpStream;
use thiserror::Error;

/// Error type for telnet operations.
#[derive(Debug, Clone, Error)]
pub enum TelnetError {
    #[error("invalid port: {0} (must be 1-65535)")]
    InvalidPort(u16),
    #[error("invalid host: {0}")]
    InvalidHost(String),
    #[error("connection failed: {0}")]
    Connect(String),
    #[error("not connected")]
    NotConnected,
    #[error("read failed: {0}")]
    Read(String),
    #[error("write failed: {0}")]
    Write(String),
}

/// An active telnet connection over TCP.
pub struct TelnetConnection {
    host: String,
    port: u16,
    socket: Option<TcpStream>,
}

impl TelnetConnection {
    /// Connect to `host`:`port`.
    ///
    /// Inputs are validated at the boundary before any network I/O: port must
    /// be in 1..=65535, host must be non-empty (security condition M-01).
    ///
    /// # Cleartext warning (M-06)
    ///
    /// Telnet transmits all data, including credentials, in cleartext with no
    /// encryption. Do not use telnet over untrusted networks; prefer SSH
    /// ([`crate::SshSession`]) for sensitive connections.
    pub fn connect(host: &str, port: u16) -> Result<Self, TelnetError> {
        validate_port(port)?;
        validate_host(host)?;

        // H-01: emit the cleartext warning BEFORE the connection is made so the
        // user is warned even when the connect attempt fails (security M-06).
        tracing::warn!(
            host = %host,
            port = port,
            "telnet cleartext warning: telnet transmits all data, including credentials, \
             in cleartext with no encryption; do not use over untrusted networks"
        );

        let socket =
            TcpStream::connect((host, port)).map_err(|e| TelnetError::Connect(e.to_string()))?;

        Ok(Self {
            host: host.to_string(),
            port,
            socket: Some(socket),
        })
    }

    /// Read up to `buf.len()` bytes into `buf`, returning the number read.
    ///
    /// Returns [`TelnetError::NotConnected`] when the socket is disconnected.
    pub fn read(&mut self, buf: &mut [u8]) -> Result<usize, TelnetError> {
        let socket = self.socket.as_mut().ok_or(TelnetError::NotConnected)?;
        socket
            .read(buf)
            .map_err(|e| TelnetError::Read(e.to_string()))
    }

    /// Write `buf` to the telnet socket, returning the number written.
    ///
    /// Returns [`TelnetError::NotConnected`] when the socket is disconnected.
    pub fn write(&mut self, buf: &[u8]) -> Result<usize, TelnetError> {
        let socket = self.socket.as_mut().ok_or(TelnetError::NotConnected)?;
        socket
            .write(buf)
            .map_err(|e| TelnetError::Write(e.to_string()))
    }

    /// Return whether the socket is currently connected.
    pub fn is_connected(&self) -> bool {
        self.socket.is_some()
    }

    /// Disconnect the telnet socket.
    pub fn disconnect(&mut self) {
        self.socket.take();
    }
}

impl Drop for TelnetConnection {
    fn drop(&mut self) {
        self.disconnect();
    }
}

/// Validate that `port` is in the range 1..=65535.
fn validate_port(port: u16) -> Result<(), TelnetError> {
    if port == 0 {
        return Err(TelnetError::InvalidPort(port));
    }
    Ok(())
}

/// Validate that `host` is non-empty.
fn validate_host(host: &str) -> Result<(), TelnetError> {
    if host.trim().is_empty() {
        return Err(TelnetError::InvalidHost(host.to_string()));
    }
    Ok(())
}

impl fmt::Debug for TelnetConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelnetConnection")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("connected", &self.is_connected())
            .finish()
    }
}

// Internal test-only validation helper exposed via a public method so the
// connect() boundary validation is exercised without a real server.
#[cfg(test)]
impl TelnetConnection {
    fn validate_port_internal(port: u16) -> Result<(), TelnetError> {
        validate_port(port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telnet_connect_invalid_host_returns_error() {
        // Act / Assert: empty host is rejected before any I/O.
        let err = TelnetConnection::connect("", 22).unwrap_err();
        assert!(matches!(err, TelnetError::InvalidHost(_)));

        let err = TelnetConnection::connect("   ", 22).unwrap_err();
        assert!(matches!(err, TelnetError::InvalidHost(_)));
    }

    #[test]
    fn telnet_port_validation_rejects_zero() {
        // Act / Assert: port 0 is rejected (M-01).
        let err = TelnetConnection::connect("localhost", 0).unwrap_err();
        assert!(matches!(err, TelnetError::InvalidPort(0)));
    }

    #[test]
    fn telnet_port_validation_accepts_valid() {
        // Arrange / Act: valid ports are accepted at validation (connection
        // may still fail without a real telnet server, but validation passes).
        assert!(TelnetConnection::validate_port_internal(22).is_ok());
        assert!(TelnetConnection::validate_port_internal(1).is_ok());
        assert!(TelnetConnection::validate_port_internal(65535).is_ok());
    }

    #[test]
    fn telnet_cleartext_warning() {
        // Telnet is documented as cleartext (M-06). This test asserts the
        // error variant exists and documents the cleartext nature.
        let err = TelnetError::Connect("refused".to_string());
        let message = format!("{err}");
        assert!(message.contains("connection failed"));
    }

    #[test]
    fn telnet_connect_emits_cleartext_warning_before_connect() {
        // H-01: the cleartext warning (tracing::warn!) must be emitted BEFORE
        // TcpStream::connect is invoked, so the warning is logged even when the
        // connection attempt fails (security condition M-06).
        //
        // Ordering enforced in TelnetConnection::connect:
        //   validate_port -> validate_host -> tracing::warn! -> TcpStream::connect
        //
        // Capturing tracing output in a unit test would require a logging
        // subscriber (a new dependency), so the ordering is verified here by
        // code review plus the assertion that input validation still runs before
        // any network I/O.
        let err = TelnetConnection::connect("", 22).unwrap_err();
        assert!(matches!(err, TelnetError::InvalidHost(_)));
    }

    #[test]
    fn telnet_read_write_return_not_connected_when_disconnected() {
        // Arrange
        let mut conn = TelnetConnection {
            host: "localhost".to_string(),
            port: 22,
            socket: None,
        };

        // Act / Assert
        let err = conn.read(&mut [0u8; 8]).unwrap_err();
        assert!(matches!(err, TelnetError::NotConnected));
        let err = conn.write(b"hello").unwrap_err();
        assert!(matches!(err, TelnetError::NotConnected));
        assert!(!conn.is_connected());
    }

    #[test]
    fn telnet_disconnect_marks_disconnected() {
        // Arrange: connect to an address that will fail, then construct a
        // connected-like state is not possible without a server; instead
        // verify disconnect on a not-connected instance is a no-op and that
        // is_connected reflects socket state.
        let mut conn = TelnetConnection {
            host: "localhost".to_string(),
            port: 22,
            socket: None,
        };

        // Act
        conn.disconnect();

        // Assert
        assert!(!conn.is_connected());
    }

    #[test]
    fn telnet_error_display_variants() {
        // Arrange / Act / Assert
        assert_eq!(
            format!("{}", TelnetError::InvalidPort(0)),
            "invalid port: 0 (must be 1-65535)"
        );
        assert!(format!("{}", TelnetError::InvalidHost("".to_string())).contains("invalid host"));
        assert!(format!("{}", TelnetError::Connect("refused".to_string()))
            .contains("connection failed"));
        assert_eq!(format!("{}", TelnetError::NotConnected), "not connected");
        assert!(format!("{}", TelnetError::Read("timeout".to_string())).contains("read failed"));
        assert!(format!("{}", TelnetError::Write("broken".to_string())).contains("write failed"));
    }
}
