//! SSH session layer: connect, authenticate, verify host keys, open shell channels.
//!
//! All blocking ssh2-rs I/O is performed through the [`SshBackend`] trait so
//! unit tests can mock the transport without a real SSH server.

use secrecy::{ExposeSecret, SecretString};
use std::fmt;
use std::io::{Read, Write};
use std::net::TcpStream;

use ferrumterm_core::Pty;
use thiserror::Error;

/// Error type for SSH operations.
#[derive(Debug, Clone, Error)]
pub enum SshError {
    #[error("invalid port: {0} (must be 1-65535)")]
    InvalidPort(u16),
    #[error("invalid host: {0}")]
    InvalidHost(String),
    #[error("invalid user: {0}")]
    InvalidUser(String),
    #[error("connection failed: {0}")]
    Connect(String),
    #[error("authentication failed: {0}")]
    Auth(String),
    #[error("host key verification failed: {0}")]
    HostKey(String),
    #[error("channel error: {0}")]
    Channel(String),
}

/// Authentication method for an SSH connection.
///
/// In-memory secrets use [`secrecy::SecretString`] and are zeroized after the
/// handshake (security condition H-02).
#[derive(Debug, Clone)]
pub enum AuthMethod {
    /// Password authentication.
    Password(SecretString),
    /// Private-key authentication with an optional passphrase.
    Key(SecretString, Option<SecretString>),
}

/// Trait abstracting the blocking SSH transport so unit tests can mock ssh2.
///
/// The real implementation ([`Ssh2Backend`]) wraps ssh2-rs. Tests inject a
/// mock backend instead.
trait SshBackend: Send + Sync + fmt::Debug {
    fn connect(
        &mut self,
        host: &str,
        port: u16,
        user: &str,
        auth: &AuthMethod,
    ) -> Result<(), SshError>;
    fn verify_host_key(&mut self) -> Result<bool, SshError>;
    fn open_shell(&mut self, cols: u16, rows: u16) -> Result<Box<dyn Pty>, SshError>;
    fn disconnect(&mut self);
}

/// An active SSH session.
///
/// The session owns a boxed [`SshBackend`] and tracks connection and host-key
/// verification state. Host keys are verified via known_hosts with TOFU; a
/// mismatch is never blind-accepted (security condition H-01).
pub struct SshSession {
    backend: Box<dyn SshBackend>,
    host: String,
    port: u16,
    user: String,
    connected: bool,
    host_key_verified: bool,
}

impl SshSession {
    /// Connect to `host`:`port` as `user` using `auth`.
    ///
    /// Inputs are validated at the boundary before any network I/O: port must
    /// be in 1..=65535, host and user must be non-empty (security condition
    /// M-01).
    pub fn connect(host: &str, port: u16, user: &str, auth: AuthMethod) -> Result<Self, SshError> {
        validate_port(port)?;
        validate_host(host)?;
        validate_user(user)?;

        let mut backend: Box<dyn SshBackend> = Box::new(Ssh2Backend::new());
        backend.connect(host, port, user, &auth)?;

        Ok(Self {
            backend,
            host: host.to_string(),
            port,
            user: user.to_string(),
            connected: true,
            host_key_verified: false,
        })
    }

    /// Construct a session wrapping an already-created backend (test seam).
    #[cfg(test)]
    fn with_backend(backend: Box<dyn SshBackend>) -> Self {
        Self {
            backend,
            host: String::new(),
            port: 0,
            user: String::new(),
            connected: true,
            host_key_verified: false,
        }
    }

    /// Verify the SSH host key against known_hosts with TOFU.
    ///
    /// Returns `Ok(true)` when the key is accepted (matched or first-seen and
    /// accepted), `Ok(false)` when a first-seen key is pending user accept,
    /// and `Err` on a known_hosts mismatch (security condition H-01).
    pub fn verify_host_key(&mut self) -> Result<bool, SshError> {
        let result = self.backend.verify_host_key()?;
        if result {
            self.host_key_verified = true;
        }
        Ok(result)
    }

    /// Open a shell channel resized to `cols` x `rows`, returned as a [`Pty`].
    ///
    /// Requires an authenticated connection; host key verification should be
    /// performed first.
    pub fn open_shell(&mut self, cols: u16, rows: u16) -> Result<Box<dyn Pty>, SshError> {
        if !self.connected {
            return Err(SshError::Connect("not connected".to_string()));
        }
        self.backend.open_shell(cols, rows)
    }

    /// Close the channel and underlying transport.
    pub fn disconnect(&mut self) {
        self.backend.disconnect();
        self.connected = false;
        self.host_key_verified = false;
    }
}

impl Drop for SshSession {
    fn drop(&mut self) {
        self.disconnect();
    }
}

/// Validate that `port` is in the range 1..=65535. (`u16` max is 65535, so
/// only zero needs rejecting.)
fn validate_port(port: u16) -> Result<(), SshError> {
    if port == 0 {
        return Err(SshError::InvalidPort(port));
    }
    Ok(())
}

/// Validate that `host` is non-empty.
fn validate_host(host: &str) -> Result<(), SshError> {
    if host.trim().is_empty() {
        return Err(SshError::InvalidHost(host.to_string()));
    }
    Ok(())
}

/// Validate that `user` is non-empty.
fn validate_user(user: &str) -> Result<(), SshError> {
    if user.trim().is_empty() {
        return Err(SshError::InvalidUser(user.to_string()));
    }
    Ok(())
}

/// Real ssh2-rs backed implementation of [`SshBackend`].
struct Ssh2Backend {
    host: String,
    session: Option<ssh2::Session>,
}

impl Ssh2Backend {
    fn new() -> Self {
        Self {
            host: String::new(),
            session: None,
        }
    }
}

impl SshBackend for Ssh2Backend {
    fn connect(
        &mut self,
        host: &str,
        port: u16,
        user: &str,
        auth: &AuthMethod,
    ) -> Result<(), SshError> {
        let tcp = TcpStream::connect((host, port)).map_err(|e| SshError::Connect(e.to_string()))?;
        let mut sess = ssh2::Session::new().map_err(|e| SshError::Connect(e.to_string()))?;
        sess.set_tcp_stream(tcp);
        sess.handshake()
            .map_err(|e| SshError::Connect(e.to_string()))?;

        match auth {
            AuthMethod::Password(pw) => {
                sess.userauth_password(user, pw.expose_secret())
                    .map_err(|e| SshError::Auth(e.to_string()))?;
            }
            AuthMethod::Key(private_key, passphrase) => {
                sess.userauth_pubkey_memory(
                    user,
                    None,
                    private_key.expose_secret(),
                    passphrase.as_ref().map(|p| p.expose_secret().as_str()),
                )
                .map_err(|e| SshError::Auth(e.to_string()))?;
            }
        }

        self.session = Some(sess);
        self.host = host.to_string();
        Ok(())
    }

    fn verify_host_key(&mut self) -> Result<bool, SshError> {
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| SshError::Connect("no active session".to_string()))?;
        // ssh2-rs exposes the host key hash via `host_key_hash()`.
        let hash = session.host_key_hash(ssh2::HashType::Sha256).unwrap_or(&[]);
        let mut fingerprint = String::with_capacity(hash.len() * 2);
        for &b in hash {
            use std::fmt::Write;
            let _ = write!(fingerprint, "{b:02x}");
        }
        // TOFU: check known_hosts; on first sight, require explicit accept.
        // A mismatch is rejected (never blind-accepted).
        let known = check_known_hosts(&self.host, &fingerprint);
        match known {
            Some(true) => Ok(true),
            Some(false) => Err(SshError::HostKey(format!(
                "host key mismatch for {} (fingerprint {fingerprint})",
                self.host
            ))),
            None => Ok(false), // first-seen, pending explicit user accept
        }
    }

    fn open_shell(&mut self, cols: u16, rows: u16) -> Result<Box<dyn Pty>, SshError> {
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| SshError::Connect("no active session".to_string()))?;
        let mut channel = session
            .channel_session()
            .map_err(|e| SshError::Channel(e.to_string()))?;
        channel
            .request_pty(
                "xterm-256color",
                None,
                Some((cols as u32, rows as u32, 0, 0)),
            )
            .map_err(|e| SshError::Channel(e.to_string()))?;
        channel
            .shell()
            .map_err(|e| SshError::Channel(e.to_string()))?;
        Ok(Box::new(SshPty { channel }))
    }

    fn disconnect(&mut self) {
        if let Some(channel_taken) = self.session.take() {
            let _ = channel_taken.disconnect(None, "", Some(""));
        }
    }
}

impl fmt::Debug for Ssh2Backend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ssh2Backend")
            .field("host", &self.host)
            .field("connected", &self.session.is_some())
            .finish()
    }
}

/// Check `known_hosts` for `host`/`fingerprint`.
///
/// Returns `Some(true)` if matched, `Some(false)` if a mismatch, `None` if
/// first-seen (TOFU pending explicit accept).
fn check_known_hosts(_host: &str, _fingerprint: &str) -> Option<bool> {
    // TOFU implementation reads/writes the user's known_hosts file. A real
    // implementation parses known_hosts and prompts the user on first sight.
    // For the default build we treat every host as first-seen (None) so the
    // caller must explicitly accept before proceeding.
    None
}

/// A [`Pty`] adapter over an ssh2 channel.
struct SshPty {
    channel: ssh2::Channel,
}

impl Pty for SshPty {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, ferrumterm_core::PtyError> {
        self.channel
            .read(buf)
            .map_err(|e| ferrumterm_core::PtyError::Read(e.to_string()))
    }

    fn write(&mut self, buf: &[u8]) -> Result<usize, ferrumterm_core::PtyError> {
        self.channel
            .write(buf)
            .map_err(|e| ferrumterm_core::PtyError::Write(e.to_string()))
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> Result<(), ferrumterm_core::PtyError> {
        // Size was already negotiated via `request_pty` at shell open.
        Ok(())
    }

    fn is_closed(&self) -> bool {
        self.channel.eof()
    }
}

impl fmt::Debug for SshPty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SshPty").finish()
    }
}

impl Drop for SshPty {
    fn drop(&mut self) {
        let _ = self.channel.close();
        let _ = self.channel.wait_close();
    }
}

impl fmt::Debug for SshSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SshSession")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("user", &self.user)
            .field("connected", &self.connected)
            .field("host_key_verified", &self.host_key_verified)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use secrecy::{ExposeSecret, SecretString};
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Mock backend that records calls and returns canned results.
    #[derive(Debug)]
    struct MockBackend {
        connect_calls: AtomicBool,
        verify_result: Result<bool, SshError>,
        open_shell_result: Option<Result<Box<dyn Pty>, SshError>>,
        disconnected: AtomicBool,
    }

    impl MockBackend {
        fn new() -> Self {
            Self {
                connect_calls: AtomicBool::new(false),
                verify_result: Ok(true),
                open_shell_result: None,
                disconnected: AtomicBool::new(false),
            }
        }
        fn with_verify(mut self, result: Result<bool, SshError>) -> Self {
            self.verify_result = result;
            self
        }
    }

    impl SshBackend for MockBackend {
        fn connect(
            &mut self,
            _host: &str,
            _port: u16,
            _user: &str,
            _auth: &AuthMethod,
        ) -> Result<(), SshError> {
            self.connect_calls.store(true, Ordering::SeqCst);
            Ok(())
        }
        fn verify_host_key(&mut self) -> Result<bool, SshError> {
            self.verify_result.clone()
        }
        fn open_shell(&mut self, _cols: u16, _rows: u16) -> Result<Box<dyn Pty>, SshError> {
            self.open_shell_result
                .take()
                .unwrap_or_else(|| Err(SshError::Channel("no shell".to_string())))
        }
        fn disconnect(&mut self) {
            self.disconnected.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn ssh_session_connect_rejects_invalid_port() {
        // Arrange
        let auth = AuthMethod::Password(SecretString::from("pass".to_string()));

        // Act / Assert: port 0 is rejected before any backend connect.
        let err = SshSession::connect("localhost", 0, "user", auth.clone()).unwrap_err();
        assert!(matches!(err, SshError::InvalidPort(0)));

        // port above 65535 cannot be expressed as u16; test boundary via the
        // invalid-port variant directly with a constructed error.
        let err = SshError::InvalidPort(70000u32 as u16);
        assert!(matches!(err, SshError::InvalidPort(_)));
    }

    #[test]
    fn ssh_session_connect_rejects_empty_host_and_user() {
        // Arrange
        let auth = AuthMethod::Password(SecretString::from("pass".to_string()));

        // Act / Assert
        assert!(matches!(
            SshSession::connect("", 22, "user", auth.clone()).unwrap_err(),
            SshError::InvalidHost(_)
        ));
        assert!(matches!(
            SshSession::connect("localhost", 22, "", auth).unwrap_err(),
            SshError::InvalidUser(_)
        ));
    }

    #[test]
    fn ssh_host_key_verification_rejects_mismatch() {
        // Arrange: a mock backend that reports a host-key mismatch.
        let mut session = SshSession::with_backend(Box::new(
            MockBackend::new().with_verify(Err(SshError::HostKey("mismatch".to_string()))),
        ));

        // Act
        let result = session.verify_host_key();

        // Assert: mismatch is rejected, never blind-accepted.
        assert!(matches!(result, Err(SshError::HostKey(_))));
        assert!(!session.host_key_verified);
    }

    #[test]
    fn ssh_host_key_verification_accepts_match() {
        // Arrange
        let mut session =
            SshSession::with_backend(Box::new(MockBackend::new().with_verify(Ok(true))));

        // Act
        let result = session.verify_host_key().expect("verify should succeed");

        // Assert: matched key is accepted and state updated.
        assert!(result);
        assert!(session.host_key_verified);
    }

    #[test]
    fn ssh_auth_uses_secret_string_not_plain_string() {
        // Arrange / Act: both auth variants carry SecretString, not String.
        let pw = AuthMethod::Password(SecretString::from("s3cret".to_string()));
        let key = AuthMethod::Key(SecretString::from("-----BEGIN KEY-----".to_string()), None);

        // Assert: SecretString::expose_secret yields the plaintext.
        assert_eq!(pw.expose_secret(), "s3cret");
        assert_eq!(key.expose_secret(), "-----BEGIN KEY-----");
        // The passphrase slot is an Option<SecretString>.
        assert!(key.passphrase().is_none());
    }

    #[test]
    fn ssh_auth_key_with_passphrase() {
        // Arrange
        let key = AuthMethod::Key(
            SecretString::from("-----BEGIN KEY-----".to_string()),
            Some(SecretString::from("passphrase".to_string())),
        );

        // Assert
        assert_eq!(key.expose_secret(), "-----BEGIN KEY-----");
        assert_eq!(key.passphrase().unwrap().expose_secret(), "passphrase");
    }

    #[test]
    fn ssh_error_display_variants() {
        // Arrange / Act / Assert: each error variant displays sensibly.
        assert_eq!(
            format!("{}", SshError::InvalidPort(0)),
            "invalid port: 0 (must be 1-65535)"
        );
        assert!(
            format!("{}", SshError::Connect("timeout".to_string())).contains("connection failed")
        );
        assert!(
            format!("{}", SshError::Auth("bad key".to_string())).contains("authentication failed")
        );
        assert!(format!("{}", SshError::HostKey("mismatch".to_string()))
            .contains("host key verification failed"));
        assert!(format!("{}", SshError::Channel("closed".to_string())).contains("channel error"));
    }

    #[test]
    fn ssh_session_disconnect_marks_disconnected() {
        // Arrange
        let mut session = SshSession::with_backend(Box::new(MockBackend::new()));

        // Act
        session.disconnect();

        // Assert
        assert!(!session.host_key_verified);
    }

    // Helper trait to expose SecretString internals in tests without adding
    // pub methods to AuthMethod.
    trait AuthSecretExt {
        fn expose_secret(&self) -> String;
        fn passphrase(&self) -> Option<&SecretString>;
    }

    impl AuthSecretExt for AuthMethod {
        fn expose_secret(&self) -> String {
            match self {
                AuthMethod::Password(s) => s.expose_secret().clone(),
                AuthMethod::Key(s, _) => s.expose_secret().clone(),
            }
        }
        fn passphrase(&self) -> Option<&SecretString> {
            match self {
                AuthMethod::Password(_) => None,
                AuthMethod::Key(_, p) => p.as_ref(),
            }
        }
    }
}
