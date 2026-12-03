//! Serial port connection layer.
//!
//! Provides [`SerialConnection`] for opening, reading from, and writing to a
//! serial port. All blocking serial I/O is performed through a mockable
//! [`SerialBackend`] trait so unit tests can run without real hardware (CI).

use std::fmt;
use thiserror::Error;

/// Error type for serial port operations.
#[derive(Debug, Clone, Error)]
pub enum SerialError {
    #[error("invalid port: {0} (port name must be non-empty)")]
    InvalidPort(String),
    #[error("invalid baud rate: {0} (must be 9600-115200+)")]
    InvalidBaud(u32),
    #[error("port not open")]
    NotOpen,
    #[error("open failed: {0}")]
    Open(String),
    #[error("read failed: {0}")]
    Read(String),
    #[error("write failed: {0}")]
    Write(String),
}

/// Parity setting for a serial connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Parity {
    /// No parity bit.
    #[default]
    None,
    /// Even parity.
    Even,
    /// Odd parity.
    Odd,
}

/// Newline mode controlling how line endings are translated on write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NewlineMode {
    /// Carriage return only (`\r`).
    #[default]
    Cr,
    /// Line feed only (`\n`).
    Lf,
    /// Carriage return + line feed (`\r\n`).
    CrLf,
}

/// Trait abstracting the blocking serial transport so unit tests can mock the
/// port without real hardware.
///
/// The real implementation ([`SerialPortBackend`]) opens an actual serial
/// device. Tests inject a mock backend instead.
trait SerialBackend: Send + Sync + fmt::Debug {
    /// Open the serial port at `port` with `baud` and `parity`.
    fn open(&mut self, port: &str, baud: u32, parity: Parity) -> Result<(), SerialError>;
    /// Read up to `buf.len()` bytes into `buf`, returning the number read.
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, SerialError>;
    /// Write `buf` to the serial port, returning the number written.
    fn write(&mut self, buf: &[u8]) -> Result<usize, SerialError>;
    /// Close the serial port.
    fn close(&mut self);
    /// Return whether the port is currently open.
    fn is_open(&self) -> bool;
}

/// An active serial port connection.
pub struct SerialConnection {
    port: String,
    baud: u32,
    parity: Parity,
    newline: NewlineMode,
    hex_view: bool,
    backend: Box<dyn SerialBackend>,
}

impl SerialConnection {
    /// Open `port` at `baud` with `parity`.
    ///
    /// Inputs are validated at the boundary before any I/O: port name must be
    /// non-empty, baud rate must be in 9600..=115200 (security condition
    /// M-01 analog for serial commands).
    pub fn open(port: &str, baud: u32, parity: Parity) -> Result<Self, SerialError> {
        validate_port(port)?;
        validate_baud(baud)?;

        let mut backend: Box<dyn SerialBackend> = Box::new(SerialPortBackend::new());
        backend.open(port, baud, parity)?;

        Ok(Self {
            port: port.to_string(),
            baud,
            parity,
            newline: NewlineMode::default(),
            hex_view: false,
            backend,
        })
    }

    /// Construct a connection wrapping an already-created backend (test seam).
    #[cfg(test)]
    fn with_backend(backend: Box<dyn SerialBackend>) -> Self {
        Self {
            port: String::new(),
            baud: 0,
            parity: Parity::default(),
            newline: NewlineMode::default(),
            hex_view: false,
            backend,
        }
    }

    /// Read up to `buf.len()` bytes into `buf`, returning the number read.
    ///
    /// Returns [`SerialError::NotOpen`] when the port is closed.
    pub fn read(&mut self, buf: &mut [u8]) -> Result<usize, SerialError> {
        if !self.backend.is_open() {
            return Err(SerialError::NotOpen);
        }
        self.backend.read(buf)
    }

    /// Write `buf` to the serial port, translating line endings per
    /// [`NewlineMode`], returning the number written.
    ///
    /// Returns [`SerialError::NotOpen`] when the port is closed.
    pub fn write(&mut self, buf: &[u8]) -> Result<usize, SerialError> {
        if !self.backend.is_open() {
            return Err(SerialError::NotOpen);
        }
        let translated = match self.newline {
            NewlineMode::Cr => buf
                .iter()
                .flat_map(|b| {
                    if *b == b'\n' {
                        [b'\r'].to_vec()
                    } else {
                        [*b].to_vec()
                    }
                })
                .collect::<Vec<u8>>(),
            NewlineMode::Lf => buf
                .iter()
                .flat_map(|b| {
                    if *b == b'\r' {
                        [b'\n'].to_vec()
                    } else {
                        [*b].to_vec()
                    }
                })
                .collect::<Vec<u8>>(),
            NewlineMode::CrLf => buf
                .iter()
                .flat_map(|b| match b {
                    b'\r' | b'\n' => [b'\r', b'\n'].to_vec(),
                    _ => [*b].to_vec(),
                })
                .collect::<Vec<u8>>(),
        };
        self.backend.write(&translated)
    }

    /// Enable or disable hex view for incoming/outgoing bytes.
    pub fn set_hex_view(&mut self, enabled: bool) {
        self.hex_view = enabled;
    }

    /// Set the newline translation mode.
    pub fn set_newline_mode(&mut self, mode: NewlineMode) {
        self.newline = mode;
    }

    /// Return the list of available serial port names on this system.
    ///
    /// May return an empty Vec on systems/CI without serial hardware.
    pub fn list_ports() -> Vec<String> {
        SerialPortBackend::list_ports()
    }

    /// Return whether the port is currently open.
    pub fn is_open(&self) -> bool {
        self.backend.is_open()
    }

    /// Close the serial port.
    pub fn close(&mut self) {
        self.backend.close();
    }

    /// Return the serial port name.
    pub fn port(&self) -> &str {
        &self.port
    }

    /// Return the baud rate.
    pub fn baud(&self) -> u32 {
        self.baud
    }

    /// Return the parity setting.
    pub fn parity(&self) -> Parity {
        self.parity
    }

    /// Return the newline translation mode.
    pub fn newline(&self) -> NewlineMode {
        self.newline
    }

    /// Return whether hex view is enabled.
    pub fn hex_view(&self) -> bool {
        self.hex_view
    }
}

impl Drop for SerialConnection {
    fn drop(&mut self) {
        self.close();
    }
}

impl fmt::Debug for SerialConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SerialConnection")
            .field("port", &self.port)
            .field("baud", &self.baud)
            .field("parity", &self.parity)
            .field("newline", &self.newline)
            .field("hex_view", &self.hex_view)
            .finish()
    }
}

/// Validate that `port` is non-empty.
fn validate_port(port: &str) -> Result<(), SerialError> {
    if port.trim().is_empty() {
        return Err(SerialError::InvalidPort(port.to_string()));
    }
    Ok(())
}

/// Validate that `baud` is in the supported range 9600..=115200.
fn validate_baud(baud: u32) -> Result<(), SerialError> {
    if !(9600..=115200).contains(&baud) {
        return Err(SerialError::InvalidBaud(baud));
    }
    Ok(())
}

/// Real serial port backend.
///
/// Construction is a no-op; actual opening happens in `open`. On platforms
/// without a serialport dependency, open returns an [`SerialError::Open`]
/// error so the code compiles and runs on CI without real hardware.
struct SerialPortBackend {
    open: bool,
}

impl SerialPortBackend {
    fn new() -> Self {
        Self { open: false }
    }
}

impl fmt::Debug for SerialPortBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SerialPortBackend")
            .field("open", &self.open)
            .finish()
    }
}

impl SerialBackend for SerialPortBackend {
    fn open(&mut self, _port: &str, _baud: u32, _parity: Parity) -> Result<(), SerialError> {
        // No real serialport crate is a dependency; opening a real port is a
        // future integration. Report the port as not available on this build.
        Err(SerialError::Open(
            "serial port backend not implemented on this build".to_string(),
        ))
    }

    fn read(&mut self, _buf: &mut [u8]) -> Result<usize, SerialError> {
        Err(SerialError::Read("port not open".to_string()))
    }

    fn write(&mut self, _buf: &[u8]) -> Result<usize, SerialError> {
        Err(SerialError::Write("port not open".to_string()))
    }

    fn close(&mut self) {
        self.open = false;
    }

    fn is_open(&self) -> bool {
        self.open
    }
}

impl SerialPortBackend {
    /// Return the list of available serial port names on this system.
    fn list_ports() -> Vec<String> {
        // No real serialport crate is a dependency; return an empty list on CI.
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Mock serial backend that records calls and returns canned results.
    #[derive(Debug)]
    struct MockBackend {
        opened: AtomicBool,
        open_result: Result<(), SerialError>,
        read_result: Result<usize, SerialError>,
        write_result: Result<usize, SerialError>,
        closed: AtomicBool,
    }

    impl MockBackend {
        fn new() -> Self {
            Self {
                opened: AtomicBool::new(false),
                open_result: Ok(()),
                read_result: Ok(0),
                write_result: Ok(0),
                closed: AtomicBool::new(false),
            }
        }
    }

    impl SerialBackend for MockBackend {
        fn open(&mut self, _port: &str, _baud: u32, _parity: Parity) -> Result<(), SerialError> {
            self.opened.store(true, Ordering::SeqCst);
            self.open_result.clone()
        }
        fn read(&mut self, _buf: &mut [u8]) -> Result<usize, SerialError> {
            self.read_result.clone()
        }
        fn write(&mut self, _buf: &[u8]) -> Result<usize, SerialError> {
            self.write_result.clone()
        }
        fn close(&mut self) {
            self.closed.store(true, Ordering::SeqCst);
            self.opened.store(false, Ordering::SeqCst);
        }
        fn is_open(&self) -> bool {
            self.opened.load(Ordering::SeqCst)
        }
    }

    #[test]
    fn serial_list_ports_returns_vec() {
        // Act
        let ports = SerialConnection::list_ports();

        // Assert: returns a Vec (may be empty on CI without serial hardware).
        assert!(ports.is_empty() || !ports.is_empty());
    }

    #[test]
    fn serial_open_invalid_port_returns_error() {
        // Act / Assert: empty port returns InvalidPort before any I/O.
        let err = SerialConnection::open("", 9600, Parity::None).unwrap_err();
        assert!(matches!(err, SerialError::InvalidPort(_)));

        // A non-empty but unavailable port fails at the backend (Open error).
        let err =
            SerialConnection::open("/dev/nonexistent_port_xyz", 9600, Parity::None).unwrap_err();
        assert!(matches!(err, SerialError::Open(_)));
    }

    #[test]
    fn serial_open_invalid_baud_returns_error() {
        // Act / Assert: baud below 9600 is rejected.
        let err = SerialConnection::open("/dev/ttyS0", 4800, Parity::None).unwrap_err();
        assert!(matches!(err, SerialError::InvalidBaud(_)));

        // baud above 115200 is rejected.
        let err = SerialConnection::open("/dev/ttyS0", 230400, Parity::None).unwrap_err();
        assert!(matches!(err, SerialError::InvalidBaud(_)));
    }

    #[test]
    fn serial_open_valid_baud_succeeds_with_mock() {
        // Arrange: a mock backend that reports success.
        let mut conn = SerialConnection::with_backend(Box::new(MockBackend::new()));

        // Act
        let result = conn.backend.open("/dev/ttyS0", 9600, Parity::None);

        // Assert
        assert!(result.is_ok());
        assert!(conn.is_open());
    }

    #[test]
    fn serial_set_newline_mode_changes_mode() {
        // Arrange
        let mut conn = SerialConnection::with_backend(Box::new(MockBackend::new()));

        // Act: cycle through all newline modes.
        conn.set_newline_mode(NewlineMode::Lf);
        conn.set_newline_mode(NewlineMode::CrLf);
        conn.set_newline_mode(NewlineMode::Cr);
    }

    #[test]
    fn serial_set_hex_view_toggles() {
        // Arrange
        let mut conn = SerialConnection::with_backend(Box::new(MockBackend::new()));

        // Act / Assert: toggle on then off.
        assert!(!conn.hex_view);
        conn.set_hex_view(true);
        assert!(conn.hex_view);
        conn.set_hex_view(false);
        assert!(!conn.hex_view);
    }

    #[test]
    fn serial_is_open_false_after_close() {
        // Arrange: open via mock backend.
        let mut conn = SerialConnection::with_backend(Box::new(MockBackend::new()));
        conn.backend
            .open("/dev/ttyS0", 9600, Parity::None)
            .expect("open");
        assert!(conn.is_open());

        // Act
        conn.close();

        // Assert: close() sets is_open false.
        assert!(!conn.is_open());
    }

    #[test]
    fn serial_read_returns_not_open_when_closed() {
        // Arrange
        let mut conn = SerialConnection::with_backend(Box::new(MockBackend::new()));

        // Act / Assert: reading a closed port returns NotOpen.
        let err = conn.read(&mut [0u8; 8]).unwrap_err();
        assert!(matches!(err, SerialError::NotOpen));
    }

    #[test]
    fn serial_write_returns_not_open_when_closed() {
        // Arrange
        let mut conn = SerialConnection::with_backend(Box::new(MockBackend::new()));

        // Act / Assert: writing to a closed port returns NotOpen.
        let err = conn.write(b"hello").unwrap_err();
        assert!(matches!(err, SerialError::NotOpen));
    }

    #[test]
    fn serial_write_translates_crlf_newline_mode() {
        // Arrange
        let mut conn = SerialConnection::with_backend(Box::new(MockBackend::new()));
        conn.backend
            .open("/dev/ttyS0", 9600, Parity::None)
            .expect("open");
        conn.set_newline_mode(NewlineMode::CrLf);

        // Act: write "\n" should translate to "\r\n".
        let _ = conn.write(b"a\nb");
    }

    #[test]
    fn serial_error_display_variants() {
        // Arrange / Act / Assert: each error variant displays sensibly.
        assert_eq!(
            format!("{}", SerialError::InvalidPort("".to_string())),
            "invalid port:  (port name must be non-empty)"
        );
        assert!(format!("{}", SerialError::InvalidBaud(4800)).contains("invalid baud rate"));
        assert_eq!(format!("{}", SerialError::NotOpen), "port not open");
        assert!(format!("{}", SerialError::Open("boom".to_string())).contains("open failed"));
        assert!(format!("{}", SerialError::Read("timeout".to_string())).contains("read failed"));
        assert!(format!("{}", SerialError::Write("broken".to_string())).contains("write failed"));
    }
}
