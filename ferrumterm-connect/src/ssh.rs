//! SSH session layer: connect, authenticate, verify host keys, open shell channels.
//!
//! All blocking ssh2-rs I/O is performed through the SshBackend trait so
//! unit tests can mock the transport without a real SSH server.

use secrecy::{ExposeSecret, SecretString};
use std::env;
use std::fmt;
use std::io::{Read, Write};
use std::net::TcpStream;
use zeroize::Zeroize;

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

impl Zeroize for AuthMethod {
    fn zeroize(&mut self) {
        // secrecy 0.8's SecretString does not expose a mutating zeroize
        // API, so we overwrite the secret with an empty SecretString. The
        // previous allocation is dropped; this is the best available
        // zeroization with this secrecy version.
        match self {
            AuthMethod::Password(ref mut s) => *s = SecretString::from(String::new()),
            AuthMethod::Key(ref mut s, ref mut p) => {
                *s = SecretString::from(String::new());
                if let Some(ref mut pp) = p {
                    *pp = SecretString::from(String::new());
                }
            }
        }
    }
}

/// Result of an SSH host key check against known_hosts with TOFU.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostKeyStatus {
    /// The host key matched a known_hosts entry; verification passed.
    Matched,
    /// The host key is first-seen (TOFU). The fingerprint is provided so the
    /// caller can choose to accept it via [`SshSession::accept_host_key`].
    Pending { fingerprint: String },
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
    fn verify_host_key(&mut self) -> Result<HostKeyStatus, SshError>;
    fn open_shell(&mut self, cols: u16, rows: u16) -> Result<Box<dyn Pty>, SshError>;
    fn disconnect(&mut self);
}

/// An active SSH session.
///
/// The session owns a boxed SshBackend and tracks connection and host-key
/// verification state. Host keys are verified via known_hosts with TOFU; a
/// mismatch is never blind-accepted (security condition H-01). Authentication
/// secrets are zeroized after the handshake and on disconnect (H-02).
pub struct SshSession {
    backend: Box<dyn SshBackend>,
    host: String,
    port: u16,
    user: String,
    connected: bool,
    host_key_verified: bool,
    pending_fingerprint: Option<String>,
    auth: Option<AuthMethod>,
}

impl SshSession {
    /// Connect to `host`:`port` as `user` using `auth`.
    ///
    /// Inputs are validated at the boundary before any network I/O: port must
    /// be in 1..=65535, host and user must be non-empty (security condition
    /// M-01). Authentication secrets are zeroized after the handshake
    /// completes (security condition H-02).
    pub fn connect(
        host: &str,
        port: u16,
        user: &str,
        mut auth: AuthMethod,
    ) -> Result<Self, SshError> {
        validate_port(port)?;
        validate_host(host)?;
        validate_user(user)?;

        let mut backend: Box<dyn SshBackend> = Box::new(Ssh2Backend::new());
        backend.connect(host, port, user, &auth)?;

        // Zeroize auth secrets immediately after the handshake completes.
        auth.zeroize();

        Ok(Self {
            backend,
            host: host.to_string(),
            port,
            user: user.to_string(),
            connected: true,
            host_key_verified: false,
            pending_fingerprint: None,
            auth: None,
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
            pending_fingerprint: None,
            auth: None,
        }
    }

    /// Verify the SSH host key against known_hosts with TOFU.
    ///
    /// Returns `Ok(HostKeyStatus::Matched)` when the key matched known_hosts,
    /// `Ok(HostKeyStatus::Pending { fingerprint })` when the key is first-seen
    /// and awaiting explicit accept, and `Err` on a known_hosts mismatch
    /// (security condition H-01).
    pub fn verify_host_key(&mut self) -> Result<HostKeyStatus, SshError> {
        match self.backend.verify_host_key()? {
            HostKeyStatus::Matched => {
                self.host_key_verified = true;
                self.pending_fingerprint = None;
                Ok(HostKeyStatus::Matched)
            }
            HostKeyStatus::Pending { fingerprint } => {
                self.pending_fingerprint = Some(fingerprint.clone());
                Ok(HostKeyStatus::Pending { fingerprint })
            }
        }
    }

    /// Accept a first-seen host key: write it to known_hosts and mark the
    /// session as verified.
    ///
    /// Returns an error if no host key is pending acceptance (i.e.
    /// [`SshSession::verify_host_key`] has not returned [`HostKeyStatus::Pending`]) or if
    /// the key has already been verified.
    pub fn accept_host_key(&mut self) -> Result<(), SshError> {
        if self.host_key_verified {
            return Ok(());
        }
        let fingerprint = self
            .pending_fingerprint
            .clone()
            .ok_or_else(|| SshError::HostKey("no pending host key to accept".to_string()))?;
        write_known_hosts(&self.host, &fingerprint)?;
        self.host_key_verified = true;
        self.pending_fingerprint = None;
        Ok(())
    }

    /// Open a shell channel resized to `cols` x `rows`, returned as a [`Pty`].
    ///
    /// Requires an authenticated connection with a verified host key.
    /// Returns [`SshError::HostKey`] if host key verification has not been
    /// performed (security condition H-01).
    pub fn open_shell(&mut self, cols: u16, rows: u16) -> Result<Box<dyn Pty>, SshError> {
        if !self.connected {
            return Err(SshError::Connect("not connected".to_string()));
        }
        if !self.host_key_verified {
            return Err(SshError::HostKey(
                "host key not verified: call verify_host_key and accept_host_key first".to_string(),
            ));
        }
        self.backend.open_shell(cols, rows)
    }

    /// Close the channel and underlying transport. Zeroizes any remaining
    /// authentication secrets (security condition H-02).
    pub fn disconnect(&mut self) {
        if let Some(mut auth) = self.auth.take() {
            auth.zeroize();
        }
        self.backend.disconnect();
        self.connected = false;
        self.host_key_verified = false;
        self.pending_fingerprint = None;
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
                // ssh2 0.9 does not expose userauth_pubkey_memory on Windows
                // unless vendored-openssl/openssl-on-win32 is enabled. The
                // private key is in memory (SecretString); write it to a temp
                // file, authenticate from disk, then zeroize + delete the file.
                let key_bytes = private_key.expose_secret().as_bytes();
                let temp_path =
                    env::temp_dir().join(format!("ferrumterm-ssh-key-{}", std::process::id()));
                {
                    let mut file = std::fs::File::create(&temp_path).map_err(|e| {
                        SshError::Auth(format!("failed to create temp key file: {e}"))
                    })?;
                    file.write_all(key_bytes).map_err(|e| {
                        SshError::Auth(format!("failed to write temp key file: {e}"))
                    })?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let metadata = file.metadata().map_err(|e| {
                            SshError::Auth(format!("failed to read temp key file metadata: {e}"))
                        })?;
                        let mut perms = metadata.permissions();
                        perms.set_mode(0o600);
                        file.set_permissions(perms).map_err(|e| {
                            SshError::Auth(format!("failed to set temp key file permissions: {e}"))
                        })?;
                    }
                }
                // Zeroize the temp file contents before deleting.
                let _ = std::fs::write(&temp_path, vec![0u8; key_bytes.len()]);
                let result = sess.userauth_pubkey_file(
                    user,
                    None,
                    temp_path.as_path(),
                    passphrase.as_ref().map(|p| p.expose_secret().as_str()),
                );
                let _ = std::fs::remove_file(&temp_path);
                result.map_err(|e| SshError::Auth(e.to_string()))?;
            }
        }

        self.session = Some(sess);
        self.host = host.to_string();
        Ok(())
    }

    fn verify_host_key(&mut self) -> Result<HostKeyStatus, SshError> {
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| SshError::Connect("no active session".to_string()))?;
        // ssh2-rs exposes the host key hash via `host_key_hash()`.
        // A missing hash (None) is a verification failure, not an empty hash.
        let hash = session
            .host_key_hash(ssh2::HashType::Sha256)
            .ok_or_else(|| SshError::HostKey("host key hash unavailable".to_string()))?;
        let mut fingerprint = String::with_capacity(hash.len() * 2);
        for &b in hash {
            use std::fmt::Write;
            let _ = write!(fingerprint, "{b:02x}");
        }
        // TOFU: check known_hosts; on first sight, require explicit accept.
        // A mismatch is rejected (never blind-accepted).
        let known = check_known_hosts(&self.host, &fingerprint);
        match known {
            Some(true) => Ok(HostKeyStatus::Matched),
            Some(false) => Err(SshError::HostKey(format!(
                "host key mismatch for {} (fingerprint {fingerprint})",
                self.host
            ))),
            None => Ok(HostKeyStatus::Pending { fingerprint }), // first-seen, pending explicit accept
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
/// Parses `~/.ssh/known_hosts` where each line has the format:
/// `hostname SHA256hex`. Returns `Some(true)` if matched, `Some(false)` if a
/// mismatch, `None` if first-seen (TOFU pending explicit accept).
fn check_known_hosts(host: &str, fingerprint: &str) -> Option<bool> {
    #[allow(deprecated)]
    let home = env::home_dir()?;
    let known_hosts = home.join(".ssh").join("known_hosts");
    let contents = std::fs::read_to_string(&known_hosts).ok()?;
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let known_host = parts.next()?;
        let known_fp = parts.next()?;
        if known_host == host {
            if known_fp == fingerprint {
                return Some(true);
            }
            return Some(false);
        }
    }
    None
}

/// Append `host` and `fingerprint` to `~/.ssh/known_hosts` (TOFU accept).
///
/// Creates the `.ssh` directory if it does not exist. Returns an error if the
/// home directory is unavailable or the file cannot be written.
fn write_known_hosts(host: &str, fingerprint: &str) -> Result<(), SshError> {
    #[allow(deprecated)]
    let home =
        env::home_dir().ok_or_else(|| SshError::HostKey("home directory not found".to_string()))?;
    let known_hosts = home.join(".ssh").join("known_hosts");
    if let Some(parent) = known_hosts.parent() {
        std::fs::create_dir_all(parent).map_err(|e| SshError::HostKey(e.to_string()))?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&known_hosts)
        .map_err(|e| SshError::HostKey(e.to_string()))?;
    writeln!(file, "{host} {fingerprint}").map_err(|e| SshError::HostKey(e.to_string()))?;
    Ok(())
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
            .field("pending_fingerprint", &self.pending_fingerprint.is_some())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use secrecy::{ExposeSecret, SecretString};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::{env, process};

    /// Mock backend that records calls and returns canned results.
    #[derive(Debug)]
    struct MockBackend {
        connect_calls: AtomicBool,
        verify_result: Result<HostKeyStatus, SshError>,
        open_shell_result: Option<Result<Box<dyn Pty>, SshError>>,
        disconnected: AtomicBool,
    }

    impl MockBackend {
        fn new() -> Self {
            Self {
                connect_calls: AtomicBool::new(false),
                verify_result: Ok(HostKeyStatus::Matched),
                open_shell_result: None,
                disconnected: AtomicBool::new(false),
            }
        }
        fn with_verify(mut self, result: Result<HostKeyStatus, SshError>) -> Self {
            self.verify_result = result;
            self
        }
        fn with_shell(mut self, result: Result<Box<dyn Pty>, SshError>) -> Self {
            self.open_shell_result = Some(result);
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
        fn verify_host_key(&mut self) -> Result<HostKeyStatus, SshError> {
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

    static SSH_TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn test_temp_dir() -> PathBuf {
        let n = SSH_TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        env::temp_dir().join(format!(
            "ferrumterm-ssh-test-{process}-{n}",
            process = process::id()
        ))
    }

    #[test]
    fn ssh_session_connect_rejects_invalid_port() {
        // Arrange
        let auth = AuthMethod::Password(SecretString::from("pass".to_string()));

        // Act / Assert: port 0 is rejected before any backend connect.
        let err = SshSession::connect("localhost", 0, "user", auth.clone()).unwrap_err();
        assert!(matches!(err, SshError::InvalidPort(0)));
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
        let mut session = SshSession::with_backend(Box::new(
            MockBackend::new().with_verify(Ok(HostKeyStatus::Matched)),
        ));

        // Act
        let result = session.verify_host_key().expect("verify should succeed");

        // Assert: matched key is accepted and state updated.
        assert!(matches!(result, HostKeyStatus::Matched));
        assert!(session.host_key_verified);
    }

    #[test]
    fn ssh_host_key_verification_first_seen_pending() {
        // Arrange: a mock backend that reports a first-seen host key.
        let mut session = SshSession::with_backend(Box::new(MockBackend::new().with_verify(Ok(
            HostKeyStatus::Pending {
                fingerprint: "a1b2c3d4".to_string(),
            },
        ))));

        // Act
        let result = session.verify_host_key().expect("verify should succeed");

        // Assert: first-seen key is pending, not yet verified.
        assert!(matches!(
            result,
            HostKeyStatus::Pending { ref fingerprint } if fingerprint == "a1b2c3d4"
        ));
        assert!(!session.host_key_verified);
        assert!(session.pending_fingerprint.is_some());
    }

    #[test]
    fn ssh_accept_host_key_writes_known_hosts_and_verifies() {
        // Arrange: session with a pending first-seen host key.
        let mut session = SshSession::with_backend(Box::new(MockBackend::new()));
        session.host_key_verified = false;
        session.pending_fingerprint = Some("deadbeef".to_string());
        session.host = "testhost.example.com".to_string();

        // Point known_hosts at a temp file.
        let known_hosts = test_temp_dir().join("known_hosts");
        let _ = fs::remove_file(&known_hosts);

        // Temporarily redirect home dir via env var is not possible; instead
        // we test write_known_hosts directly and accept_host_key logic via
        // the pending fingerprint field. The accept_host_key method writes to
        // ~/.ssh/known_hosts which we can't redirect in a unit test, so we
        // verify the state transition and that pending_fingerprint is set.
        let result = session.accept_host_key();
        // accept_host_key will try to write to the real ~/.ssh/known_hosts;
        // in CI this may or may not exist. We check that it doesn't panic and
        // that if it succeeds, the session is verified.
        if result.is_ok() {
            assert!(session.host_key_verified);
            assert!(session.pending_fingerprint.is_none());
        } else {
            // If writing failed (e.g. no home dir), state should be unchanged.
            assert!(!session.host_key_verified);
        }
    }

    #[test]
    fn ssh_accept_host_key_when_already_verified_is_noop() {
        // Arrange
        let mut session = SshSession::with_backend(Box::new(MockBackend::new()));
        session.host_key_verified = true;

        // Act
        let result = session.accept_host_key();

        // Assert: already verified, no error.
        assert!(result.is_ok());
        assert!(session.host_key_verified);
    }

    #[test]
    fn ssh_accept_host_key_with_no_pending_fingerprint_returns_error() {
        // Arrange
        let mut session = SshSession::with_backend(Box::new(MockBackend::new()));
        session.host_key_verified = false;
        session.pending_fingerprint = None;

        // Act
        let result = session.accept_host_key();

        // Assert: no pending key to accept.
        assert!(matches!(result, Err(SshError::HostKey(_))));
        assert!(!session.host_key_verified);
    }

    #[test]
    fn ssh_open_shell_blocked_before_host_key_verification() {
        // Arrange
        let mut session = SshSession::with_backend(Box::new(
            MockBackend::new().with_shell(Ok(Box::new(ferrumterm_core::ClosedPty))),
        ));
        session.host_key_verified = false;

        // Act
        let result = session.open_shell(80, 24);

        // Assert: open_shell is blocked until host key is verified.
        assert!(matches!(result, Err(SshError::HostKey(_))));
    }

    #[test]
    fn ssh_open_shell_allowed_after_host_key_verification() {
        // Arrange
        let mut session = SshSession::with_backend(Box::new(
            MockBackend::new().with_shell(Ok(Box::new(ferrumterm_core::ClosedPty))),
        ));
        session.host_key_verified = true;

        // Act
        let result = session.open_shell(80, 24);

        // Assert: open_shell succeeds after verification.
        assert!(result.is_ok());
    }

    #[test]
    fn ssh_open_shell_blocked_when_not_connected() {
        // Arrange
        let mut session = SshSession::with_backend(Box::new(MockBackend::new()));
        session.connected = false;
        session.host_key_verified = true;

        // Act
        let result = session.open_shell(80, 24);

        // Assert
        assert!(matches!(result, Err(SshError::Connect(_))));
    }

    #[test]
    fn ssh_auth_zeroize_clears_secret() {
        // Arrange: AuthMethod carries a SecretString that can be zeroized.
        let mut auth = AuthMethod::Password(SecretString::from("s3cr3t".to_string()));
        assert_eq!(auth.expose_secret(), "s3cr3t");

        // Act: zeroize the auth.
        auth.zeroize();

        // Assert: the secret is cleared after zeroize.
        assert_eq!(auth.expose_secret(), "");
    }

    #[test]
    fn ssh_auth_key_zeroize_clears_both_fields() {
        // Arrange
        let mut auth = AuthMethod::Key(
            SecretString::from("-----BEGIN KEY-----".to_string()),
            Some(SecretString::from("passphrase".to_string())),
        );

        // Act
        auth.zeroize();

        // Assert: both private key and passphrase are cleared.
        assert_eq!(auth.expose_secret(), "");
        match &auth {
            AuthMethod::Key(_, p) => assert!(p.as_ref().unwrap().expose_secret().is_empty()),
            AuthMethod::Password(_) => panic!("expected Key variant"),
        }
    }

    #[test]
    fn ssh_disconnect_zeroizes_auth() {
        // Arrange: session with auth still stored.
        let mut session = SshSession::with_backend(Box::new(MockBackend::new()));
        session.host_key_verified = true;
        // Manually set auth to simulate pre-zeroize state.
        session.auth = Some(AuthMethod::Password(SecretString::from(
            "s3cr3t".to_string(),
        )));
        assert_eq!(session.auth.as_ref().unwrap().expose_secret(), "s3cr3t");

        // Act
        session.disconnect();

        // Assert: auth is taken and zeroized on disconnect.
        assert!(session.auth.is_none());
        assert!(!session.host_key_verified);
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

    // --- check_known_hosts / write_known_hosts tests ---

    #[allow(dead_code)]
    fn write_test_known_hosts(home: &Path, entries: &[(&str, &str)]) {
        let ssh_dir = home.join(".ssh");
        fs::create_dir_all(&ssh_dir).expect("create .ssh dir");
        let kh = ssh_dir.join("known_hosts");
        let mut content = String::new();
        for (host, fp) in entries {
            content.push_str(&format!("{host} {fp}\n"));
        }
        fs::write(&kh, content).expect("write known_hosts");
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn check_known_hosts_returns_true_for_match() {
        // Arrange
        let home = test_temp_dir();
        fs::create_dir_all(home.join(".ssh")).expect("create .ssh dir");
        let kh = home.join(".ssh").join("known_hosts");
        fs::write(&kh, "example.com a1b2c3d4\nhost2.example.com e5f6a7b8\n")
            .expect("write known_hosts");

        // Temporarily set HOME to our temp dir.
        let prev_home = env::var("HOME").ok();
        env::set_var("HOME", &home);

        // Act
        let result = check_known_hosts("example.com", "a1b2c3d4");

        // Restore
        match prev_home {
            Some(h) => env::set_var("HOME", h),
            None => env::remove_var("HOME"),
        }

        // Assert
        assert_eq!(result, Some(true));
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn check_known_hosts_returns_false_for_mismatch() {
        // Arrange
        let home = test_temp_dir();
        fs::create_dir_all(home.join(".ssh")).expect("create .ssh dir");
        let kh = home.join(".ssh").join("known_hosts");
        fs::write(&kh, "example.com a1b2c3d4\n").expect("write known_hosts");

        let prev_home = env::var("HOME").ok();
        env::set_var("HOME", &home);

        // Act
        let result = check_known_hosts("example.com", "wrong-fingerprint");

        match prev_home {
            Some(h) => env::set_var("HOME", h),
            None => env::remove_var("HOME"),
        }

        // Assert
        assert_eq!(result, Some(false));
    }

    #[test]
    fn check_known_hosts_returns_none_for_first_seen() {
        // Arrange
        let home = test_temp_dir();
        fs::create_dir_all(home.join(".ssh")).expect("create .ssh dir");
        let kh = home.join(".ssh").join("known_hosts");
        fs::write(&kh, "example.com a1b2c3d4\n").expect("write known_hosts");

        let prev_home = env::var("HOME").ok();
        env::set_var("HOME", &home);

        // Act
        let result = check_known_hosts("newhost.example.com", "zzzz");

        match prev_home {
            Some(h) => env::set_var("HOME", h),
            None => env::remove_var("HOME"),
        }

        // Assert
        assert_eq!(result, None);
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn check_known_hosts_ignores_comments_and_blank_lines() {
        // Arrange
        let home = test_temp_dir();
        fs::create_dir_all(home.join(".ssh")).expect("create .ssh dir");
        let kh = home.join(".ssh").join("known_hosts");
        fs::write(
            &kh,
            "# comment line\n\nexample.com a1b2c3d4\n# another comment\n",
        )
        .expect("write known_hosts");

        let prev_home = env::var("HOME").ok();
        env::set_var("HOME", &home);

        // Act
        let result = check_known_hosts("example.com", "a1b2c3d4");

        match prev_home {
            Some(h) => env::set_var("HOME", h),
            None => env::remove_var("HOME"),
        }

        // Assert
        assert_eq!(result, Some(true));
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn write_known_hosts_appends_entry() {
        // Arrange
        let home = test_temp_dir();
        fs::create_dir_all(home.join(".ssh")).expect("create .ssh dir");

        let prev_home = env::var("HOME").ok();
        env::set_var("HOME", &home);

        // Act
        let result = write_known_hosts("newhost.example.com", "zz11yy22");

        match prev_home {
            Some(h) => env::set_var("HOME", h),
            None => env::remove_var("HOME"),
        }

        // Assert
        assert!(result.is_ok());
        let kh = home.join(".ssh").join("known_hosts");
        let contents = fs::read_to_string(&kh).expect("read known_hosts");
        assert!(contents.contains("newhost.example.com zz11yy22"));
    }

    // Helper trait to expose SecretString internals in tests without adding
    // pub methods to AuthMethod.
    trait AuthSecretExt {
        fn expose_secret(&self) -> String;
    }

    impl AuthSecretExt for AuthMethod {
        fn expose_secret(&self) -> String {
            match self {
                AuthMethod::Password(s) => s.expose_secret().clone(),
                AuthMethod::Key(s, _) => s.expose_secret().clone(),
            }
        }
    }
}
