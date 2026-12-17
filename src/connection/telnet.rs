//! Telnet connection (Step 3.4).
//!
//! Raw TCP + NVT (Network Virtual Terminal) options negotiation.

#![allow(dead_code)]

use crate::connection::error::ConnectionError;
use crate::pty::{PtySession, RawFd};
use anyhow::{Context, Result};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;
use uuid::Uuid;

/// Telnet connection using raw TCP with NVT option negotiation.
pub struct TelnetConnection {
    id: Uuid,
    host: String,
    port: u16,
    stream: Option<TcpStream>,
    connected: AtomicBool,
    exit_status: Mutex<Option<i32>>,
}

impl TelnetConnection {
    pub fn new(id: Uuid, host: String, port: u16) -> Self {
        Self {
            id,
            host,
            port,
            stream: None,
            connected: AtomicBool::new(false),
            exit_status: Mutex::new(None),
        }
    }

    pub fn connect(&mut self) -> Result<(), ConnectionError> {
        let mut stream = TcpStream::connect((self.host.as_str(), self.port))
            .map_err(|e| ConnectionError::ConnectionRefused(e.to_string()))?;
        stream
            .set_nonblocking(true)
            .map_err(|e| ConnectionError::Telnet(format!("set_nonblocking: {}", e)))?;

        // Send NVT WILL/WONT for basic options (echo, suppress go ahead, etc.)
        // Client says WILL echo, WILL suppress-go-ahead, WILL terminal-type
        let init: Vec<u8> = vec![
            0xFF, 0xFB, 0x01, // WILL Echo
            0xFF, 0xFB, 0x03, // WILL Suppress Go Ahead
            0xFF, 0xFB, 0x00, // WILL Binary
        ];
        let _ = stream.write_all(&init);

        self.stream = Some(stream);
        self.connected.store(true, Ordering::SeqCst);
        Ok(())
    }
}

impl PtySession for TelnetConnection {
    fn spawn(&mut self, _shell: &str, _cwd: Option<&str>, _env: &[(String, String)]) -> Result<()> {
        if !self.connected.load(Ordering::SeqCst) {
            self.connect().map_err(|e| anyhow::anyhow!(e))?;
        }
        Ok(())
    }

    fn read_output(&mut self) -> Result<Option<Vec<u8>>> {
        let stream = self.stream.as_mut().context("Telnet not connected")?;
        let mut buf = [0u8; 4096];
        match stream.read(&mut buf) {
            Ok(0) => Ok(None), // EOF / connection closed
            Ok(n) => {
                // Strip IAC sequences for basic NVT processing
                let data = filter_telnet_commands(&buf[..n]);
                if data.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(data))
                }
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(anyhow::anyhow!(e).context("telnet read")),
        }
    }

    fn write_input(&mut self, input: &[u8]) -> Result<()> {
        let stream = self.stream.as_mut().context("Telnet not connected")?;
        // Escape any IAC (0xFF) bytes by doubling them (NVT escaping)
        let mut escaped = Vec::with_capacity(input.len() * 2);
        for &b in input {
            if b == 0xFF {
                escaped.push(0xFF);
                escaped.push(0xFF);
            } else {
                escaped.push(b);
            }
        }
        stream.write_all(&escaped)?;
        Ok(())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> Result<()> {
        // Telnet NAWS (Negotiate About Window Size) option could be sent here.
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
        None
    }
}

/// Filter out Telnet IAC command sequences from received data.
/// Returns the remaining user data.
fn filter_telnet_commands(data: &[u8]) -> Vec<u8> {
    let mut result = Vec::new();
    let mut i = 0;
    while i < data.len() {
        if data[i] == 0xFF {
            // IAC byte - skip command sequence
            if i + 1 < data.len() {
                match data[i + 1] {
                    0xFF => {
                        // Escaped IAC -> literal 0xFF
                        result.push(0xFF);
                        i += 2;
                    }
                    0xFA => {
                        // SB (Subnegotiation Begin) - find SE (Subnegotiation End)
                        i += 2;
                        while i < data.len() {
                            if data[i] == 0xFF && i + 1 < data.len() && data[i + 1] == 0xF0 {
                                i += 2; // Skip SE
                                break;
                            }
                            i += 1;
                        }
                    }
                    0xFB..=0xFE => {
                        // WILL, WONT, DO, DONT - 1 parameter byte each
                        i += 3;
                    }
                    b if (0xF0..=0xFE).contains(&b) => {
                        // Other IAC commands with no parameters (e.g., NOP, DM, etc.)
                        i += 2;
                    }
                    _ => {
                        // Unexpected byte after IAC - skip both
                        i += 2;
                    }
                }
            } else {
                i += 1;
            }
        } else {
            result.push(data[i]);
            i += 1;
        }
    }
    result
}

impl Drop for TelnetConnection {
    fn drop(&mut self) {
        if let Some(mut stream) = self.stream.take() {
            // Try to send a clean disconnect
            let _ = stream.write_all(&[0xFF, 0xFD, 0x00]); // DONT Binary
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_filter_telnet_commands() {
        // "hello" with an escaped IAC
        let data = vec![b'h', b'e', 0xFF, 0xFF, b'l', b'l', b'o'];
        let filtered = filter_telnet_commands(&data);
        assert_eq!(filtered, vec![b'h', b'e', 0xFF, b'l', b'l', b'o']);

        // WILL Echo command should be stripped
        let data = vec![0xFF, 0xFB, 0x01, b'h', b'i'];
        let filtered = filter_telnet_commands(&data);
        assert_eq!(filtered, vec![b'h', b'i']);

        // SB ... SE subnegotiation should be stripped
        let data = vec![b'a', 0xFF, 0xFA, 0x24, 0x01, b'x', 0xFF, 0xF0, b'b']; // a + SB(terminal-type) + ... + SE + b
        let filtered = filter_telnet_commands(&data);
        assert_eq!(filtered, vec![b'a', b'b']);
    }
}
