//! FerrumTerm connection layer.

mod serial;
mod session;
mod sftp;
mod ssh;
mod telnet;
mod tmux;

pub use serial::{NewlineMode, Parity, SerialConnection, SerialError};
pub use session::{ConnectError, SessionConfig, SessionManager};
pub use sftp::{SftpBackend, SftpClient, SftpError};
pub use ssh::{AuthMethod, HostKeyStatus, SshError, SshSession};
pub use telnet::{TelnetConnection, TelnetError};
pub use tmux::{validate_session_name, TmuxClient, TmuxError, TmuxPane, TmuxSession, TmuxWindow};

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Placeholder {
        value: u32,
    }

    #[test]
    fn test_serde_derive_compiles() {
        let p = Placeholder { value: 42 };
        assert_eq!(p.value, 42);
    }
}
