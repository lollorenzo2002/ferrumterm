//! SSH connection (Step 3.1).
//!
//! Pure-Rust SSH client using `russh`. Implements `PtySession` for
//! integration with the terminal emulation core.

#![allow(dead_code)]

use crate::connection::error::ConnectionError;
use crate::pty::{PtySession, RawFd};
use anyhow::{Context, Result};
#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use uuid::Uuid;

/// SSH connection wrapping a russh client.
pub struct SshConnection {
    id: Uuid,
    host: String,
    port: u16,
    username: String,
    password: Option<String>,
    /// Channel to send input bytes to the SSH background task.
    input_tx: Option<mpsc::UnboundedSender<Vec<u8>>>,
    /// Channel to receive output bytes from the SSH background task.
    output_rx: Option<mpsc::UnboundedReceiver<Vec<u8>>>,
    /// Whether the connection is established.
    connected: AtomicBool,
    /// Exit status if the session has terminated (shared with background task).
    exit_status: Arc<Mutex<Option<i32>>>,
}

impl SshConnection {
    /// Create a new SSH connection (not yet connected).
    pub fn new(id: Uuid, host: String, port: u16, username: String) -> Self {
        Self {
            id,
            host,
            port,
            username,
            password: None,
            input_tx: None,
            output_rx: None,
            connected: AtomicBool::new(false),
            exit_status: Arc::new(Mutex::new(None)),
        }
    }

    /// Set password for authentication.
    pub fn with_password(mut self, password: String) -> Self {
        self.password = Some(password);
        self
    }

    /// Connect and authenticate, then open a session channel with PTY + shell.
    pub fn connect(&mut self) -> Result<(), ConnectionError> {
        let rt = tokio::runtime::Runtime::new().map_err(ConnectionError::Io)?;

        rt.block_on(self.connect_async())
    }

    async fn connect_async(&mut self) -> Result<(), ConnectionError> {
        let config = russh::client::Config::default();

        // Connect to the SSH server.
        let mut handle = russh::client::connect(
            Arc::new(config),
            (self.host.as_str(), self.port),
            SshHandler,
        )
        .await
        .map_err(|e| ConnectionError::ConnectionRefused(e.to_string()))?;

        // Authenticate.
        if let Some(password) = &self.password {
            handle
                .authenticate_password(self.username.clone(), password.clone())
                .await
                .map_err(|e| ConnectionError::AuthenticationFailed(e.to_string()))?;
        } else {
            handle
                .authenticate_none(self.username.clone())
                .await
                .map_err(|e| ConnectionError::AuthenticationFailed(e.to_string()))?;
        }

        // Set up channels for data exchange with background task.
        let (input_tx, input_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (output_tx, output_rx) = mpsc::unbounded_channel::<Vec<u8>>();

        let exit_status = self.exit_status.clone();

        // Spawn background task for the SSH event loop.
        tokio::spawn(async move {
            if let Err(e) = run_ssh_session(handle, input_rx, output_tx, exit_status).await {
                tracing::warn!("SSH session error: {}", e);
            }
        });

        self.input_tx = Some(input_tx);
        self.output_rx = Some(output_rx);
        self.connected.store(true, Ordering::SeqCst);

        Ok(())
    }
}

impl PtySession for SshConnection {
    fn spawn(&mut self, _shell: &str, _cwd: Option<&str>, _env: &[(String, String)]) -> Result<()> {
        // For SSH, spawn means connect (handled by connect()).
        // The shell/PTY is requested in the background task.
        if !self.connected.load(Ordering::SeqCst) {
            self.connect().map_err(|e| anyhow::anyhow!(e))?;
        }
        Ok(())
    }

    fn read_output(&mut self) -> Result<Option<Vec<u8>>> {
        let rx = self.output_rx.as_mut().context("SSH not connected")?;
        match rx.try_recv() {
            Ok(bytes) => Ok(Some(bytes)),
            Err(tokio::sync::mpsc::error::TryRecvError::Empty) => Ok(None),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => {
                Ok(None) // Connection closed
            }
        }
    }

    fn write_input(&mut self, input: &[u8]) -> Result<()> {
        let tx = self.input_tx.as_ref().context("SSH not connected")?;
        tx.send(input.to_vec())
            .map_err(|_| anyhow::anyhow!("SSH connection closed"))?;
        Ok(())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> Result<()> {
        // PTY resize would need to be sent to the background task.
        // For now, it's a no-op; the initial size is set at connect time.
        Ok(())
    }

    fn exit_status(&mut self) -> Result<Option<std::process::ExitStatus>> {
        let guard = self.exit_status.lock().unwrap();
        #[cfg(unix)]
        {
            Ok(guard.map(std::process::ExitStatus::from_raw))
        }
        #[cfg(not(unix))]
        {
            let _ = guard;
            Ok(None)
        }
    }

    fn master_fd(&self) -> Option<RawFd> {
        None // SSH doesn't have a raw FD
    }
}

/// SSH handler implementing russh's `Handler` trait.
struct SshHandler;

impl russh::client::Handler for SshHandler {
    type Error = anyhow::Error;

    async fn check_server_key(
        &mut self,
        _server_public_key: &russh::keys::PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        // Accept any host key (first-use trust model).
        Ok(true)
    }
}

/// Run the SSH session event loop in a background task.
async fn run_ssh_session(
    handle: russh::client::Handle<SshHandler>,
    mut input_rx: mpsc::UnboundedReceiver<Vec<u8>>,
    output_tx: mpsc::UnboundedSender<Vec<u8>>,
    exit_status: Arc<Mutex<Option<i32>>>,
) -> Result<(), ConnectionError> {
    // Open a session channel.
    let mut channel = handle
        .channel_open_session()
        .await
        .map_err(|e| ConnectionError::Ssh(e.to_string()))?;

    // Request an interactive PTY.
    channel
        .request_pty(
            false,
            "xterm-256color",
            80,
            24,
            0,
            0,
            &[], // terminal modes
        )
        .await
        .map_err(|e| ConnectionError::Ssh(e.to_string()))?;

    // Request a shell.
    channel
        .exec(true, "")
        .await
        .map_err(|e| ConnectionError::Ssh(e.to_string()))?;

    // Main event loop: handle incoming input and channel messages.
    loop {
        tokio::select! {
            // Input from the UI (keystrokes) -> send to SSH server.
            Some(data) = input_rx.recv() => {
                if data.is_empty() {
                    break; // Connection closed signal
                }
                if let Err(e) = channel.data(&data[..]).await {
                    tracing::warn!("SSH data send error: {}", e);
                    break;
                }
            }

            // Messages from the SSH channel.
            Some(msg) = channel.wait() => {
                match msg {
                    russh::ChannelMsg::Data { data } => {
                        let _ = output_tx.send(data.to_vec());
                    }
                    russh::ChannelMsg::ExitStatus { exit_status: code } => {
                        *exit_status.lock().unwrap() = Some(code as i32);
                        break;
                    }
                    russh::ChannelMsg::ExitSignal { .. } => {
                        break;
                    }
                    _ => {}
                }
            }

            else => break,
        }
    }

    let _ = handle
        .disconnect(russh::Disconnect::ByApplication, "", "English")
        .await;
    Ok(())
}

impl Drop for SshConnection {
    fn drop(&mut self) {
        if let Some(tx) = self.input_tx.take() {
            let _ = tx.send(Vec::new());
        }
    }
}
