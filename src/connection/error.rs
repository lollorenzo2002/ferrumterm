//! Connection error types.

#![allow(dead_code)]

use thiserror::Error;

#[derive(Error, Debug)]
pub enum ConnectionError {
    #[error("connection refused: {0}")]
    ConnectionRefused(String),

    #[error("connection timeout: {0}")]
    ConnectionTimeout(String),

    #[error("authentication failed: {0}")]
    AuthenticationFailed(String),

    #[error("SSH error: {0}")]
    Ssh(String),

    #[error("serial error: {0}")]
    Serial(String),

    #[error("telnet error: {0}")]
    Telnet(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("not connected")]
    NotConnected,

    #[error("connection closed by remote")]
    ConnectionClosed,

    #[error("not yet implemented: {0}")]
    NotImplemented(String),
}

impl From<russh::Error> for ConnectionError {
    fn from(e: russh::Error) -> Self {
        ConnectionError::Ssh(e.to_string())
    }
}
