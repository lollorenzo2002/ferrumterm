//! FerrumTerm connection layer.

mod session;
mod sftp;
mod ssh;

pub use session::{ConnectError, SessionConfig, SessionManager};
pub use sftp::{SftpClient, SftpError};
pub use ssh::{AuthMethod, SshError, SshSession};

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
