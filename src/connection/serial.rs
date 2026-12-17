//! Serial connection (Step 3.5).
//!
//! Feature-gated: `cargo build --features serial`.
//! Uses `serialport` for serial port communication.

#![allow(dead_code)]

use crate::connection::error::ConnectionError;
use crate::pty::{PtySession, RawFd};
use anyhow::{Context, Result};
use serialport::{DataBits, FlowControl, Parity, StopBits};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use uuid::Uuid;

/// Serial connection using `serialport`.
pub struct SerialConnection {
    id: Uuid,
    port_name: String,
    baud_rate: u32,
    data_bits: DataBits,
    stop_bits: StopBits,
    parity: Parity,
    flow_control: FlowControl,
    timeout: Duration,
    port: Option<Box<dyn serialport::SerialPort>>,
    connected: AtomicBool,
    exit_status: Mutex<Option<i32>>,
}

impl SerialConnection {
    pub fn new(id: Uuid, port_name: String) -> Self {
        Self {
            id,
            port_name,
            baud_rate: 9600,
            data_bits: DataBits::Eight,
            stop_bits: StopBits::One,
            parity: Parity::None,
            flow_control: FlowControl::None,
            timeout: Duration::from_millis(100),
            port: None,
            connected: AtomicBool::new(false),
            exit_status: Mutex::new(None),
        }
    }

    pub fn with_baud_rate(mut self, baud: u32) -> Self {
        self.baud_rate = baud;
        self
    }

    pub fn with_data_bits(mut self, bits: DataBits) -> Self {
        self.data_bits = bits;
        self
    }

    pub fn with_stop_bits(mut self, bits: StopBits) -> Self {
        self.stop_bits = bits;
        self
    }

    pub fn with_parity(mut self, parity: Parity) -> Self {
        self.parity = parity;
        self
    }

    pub fn with_flow_control(mut self, flow: FlowControl) -> Self {
        self.flow_control = flow;
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn connect(&mut self) -> Result<(), ConnectionError> {
        let mut port = serialport::new(&self.port_name, self.baud_rate)
            .data_bits(self.data_bits)
            .stop_bits(self.stop_bits)
            .parity(self.parity)
            .flow_control(self.flow_control)
            .timeout(self.timeout)
            .open()
            .map_err(|e| ConnectionError::Serial(e.to_string()))?;

        // Set DTR/RTS to reset some devices (e.g., Arduino)
        port.set_dtr(true).ok();
        port.set_rts(true).ok();

        self.port = Some(port);
        self.connected.store(true, Ordering::SeqCst);
        Ok(())
    }
}

impl PtySession for SerialConnection {
    fn spawn(&mut self, _shell: &str, _cwd: Option<&str>, _env: &[(String, String)]) -> Result<()> {
        if !self.connected.load(Ordering::SeqCst) {
            self.connect().map_err(|e| anyhow::anyhow!(e))?;
        }
        Ok(())
    }

    fn read_output(&mut self) -> Result<Option<Vec<u8>>> {
        let port = self.port.as_mut().context("Serial not connected")?;
        let mut buf = [0u8; 4096];
        match port.read(&mut buf) {
            Ok(0) => Ok(None),
            Ok(n) => Ok(Some(buf[..n].to_vec())),
            Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => Ok(None),
            Err(e) => Err(anyhow::anyhow!(e).context("serial read").into()),
        }
    }

    fn write_input(&mut self, input: &[u8]) -> Result<()> {
        let port = self.port.as_mut().context("Serial not connected")?;
        port.write_all(input)?;
        Ok(())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> Result<()> {
        // Serial has no concept of window size
        Ok(())
    }

    fn exit_status(&mut self) -> Result<Option<std::process::ExitStatus>> {
        let guard = self.exit_status.lock().unwrap();
        Ok(guard.map(|s| std::process::ExitStatus::from_raw(s as u32)))
    }

    fn master_fd(&self) -> Option<RawFd> {
        None
    }
}

impl Drop for SerialConnection {
    fn drop(&mut self) {
        if let Some(mut port) = self.port.take() {
            let _ = port.set_dtr(false);
            let _ = port.set_rts(false);
        }
    }
}
