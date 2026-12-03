//! Platform-gated PTY abstraction.
//!
//! Provides a [`Pty`] trait with platform-specific implementations:
//! - Linux/Unix: [`pty`](https://crates.io/crates/pty) crate (fork + master fd)
//! - Windows: [`conpty`](https://crates.io/crates/conpty) crate

use thiserror::Error;

/// Error type for PTY operations.
#[derive(Debug, Error)]
pub enum PtyError {
    #[error("failed to spawn PTY process: {0}")]
    Spawn(String),
    #[error("failed to read from PTY: {0}")]
    Read(String),
    #[error("failed to write to PTY: {0}")]
    Write(String),
    #[error("failed to resize PTY: {0}")]
    Resize(String),
    #[error("PTY is closed")]
    Closed,
}

/// Abstraction over a pseudo-terminal.
///
/// Spawns a child process attached to a PTY and provides read/write/resize
/// operations on the master side.
pub trait Pty: Send + Sync + std::fmt::Debug {
    /// Read output bytes from the PTY master.
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, PtyError>;

    /// Write input bytes to the PTY master (forwarded to the child's stdin).
    fn write(&mut self, buf: &[u8]) -> Result<usize, PtyError>;

    /// Resize the PTY terminal to `cols` x `rows`.
    fn resize(&mut self, cols: u16, rows: u16) -> Result<(), PtyError>;

    /// Returns `true` if the child process has exited and the PTY is closed.
    fn is_closed(&self) -> bool;
}

/// A PTY that is always closed: reads return [`PtyError::Closed`], writes
/// return [`PtyError::Closed`], and `is_closed` always returns `true`.
///
/// Used as a sentinel after [`Tab::close`] drops the live PTY so the child
/// process and master fd are released while the `Tab` value remains valid.
#[derive(Debug)]
pub struct ClosedPty;

impl Pty for ClosedPty {
    fn read(&mut self, _buf: &mut [u8]) -> Result<usize, PtyError> {
        Err(PtyError::Closed)
    }

    fn write(&mut self, _buf: &[u8]) -> Result<usize, PtyError> {
        Err(PtyError::Closed)
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> Result<(), PtyError> {
        Err(PtyError::Closed)
    }

    fn is_closed(&self) -> bool {
        true
    }
}

/// Spawn `command` with `args` inside a new PTY and return the master side.
///
/// Platform-dispatched: uses [`UnixPty`] on Linux and [`WindowsPty`] on Windows.
#[cfg(target_os = "linux")]
pub fn spawn_pty(command: &str, args: &[&str]) -> Result<Box<dyn Pty>, PtyError> {
    crate::pty::unix::UnixPty::spawn(command, args)
}

#[cfg(target_os = "windows")]
pub fn spawn_pty(command: &str, args: &[&str]) -> Result<Box<dyn Pty>, PtyError> {
    crate::pty::windows::WindowsPty::spawn(command, args)
}

#[cfg(target_os = "linux")]
mod unix {
    use super::Pty;
    use super::PtyError;
    use std::os::unix::io::AsRawFd;
    use std::os::unix::process::CommandExt;

    use pty::fork::Fork;

    /// Unix PTY implementation using the `pty` crate.
    ///
    /// The master fd is `dup()`ed during spawn so it remains valid after the
    /// `Fork` value is dropped (`Fork::Drop` closes the original master fd).
    /// The fd is closed when [`UnixPty`] is dropped.
    #[derive(Debug)]
    pub struct UnixPty {
        master: std::os::unix::io::RawFd,
        pid: i32,
        closed: bool,
    }

    impl UnixPty {
        /// Spawn `command` with `args` inside a new PTY and return the master side.
        pub fn spawn(command: &str, args: &[&str]) -> Result<Box<dyn Pty>, PtyError> {
            let fork = Fork::from_ptmx().map_err(|e| PtyError::Spawn(e.to_string()))?;

            match &fork {
                Fork::Parent(pid, master) => {
                    // Duplicate the master fd so it stays open after `fork`
                    // is dropped (`Fork::Drop` closes the original master fd
                    // via `Descriptor::drop` -> `libc::close`).
                    let fd = unsafe { libc::dup(master.as_raw_fd()) };
                    if fd == -1 {
                        return Err(PtyError::Spawn(std::io::Error::last_os_error().to_string()));
                    }
                    Ok(Box::new(UnixPty {
                        master: fd,
                        pid: *pid,
                        closed: false,
                    }))
                }
                Fork::Child(_) => {
                    // We are in the child process after fork(). Replace this
                    // process with the requested command. Stdin/stdout/stderr
                    // have already been dup2'd to the slave PTY by `fork()`.
                    let mut cmd = std::process::Command::new(command);
                    for arg in args {
                        cmd.arg(arg);
                    }
                    // `exec` replaces the current process image; on error we
                    // exit immediately so the child does not continue as the
                    // parent.
                    let _ = cmd.exec();
                    std::process::exit(1);
                }
            }
        }
    }

    impl Drop for UnixPty {
        fn drop(&mut self) {
            if !self.closed {
                let _ = unsafe { libc::close(self.master) };
            }
        }
    }

    impl Pty for UnixPty {
        fn read(&mut self, buf: &mut [u8]) -> Result<usize, PtyError> {
            if self.closed {
                return Err(PtyError::Closed);
            }
            unsafe {
                match libc::read(
                    self.master,
                    buf.as_mut_ptr() as *mut libc::c_void,
                    buf.len(),
                ) {
                    -1 => Err(PtyError::Read(std::io::Error::last_os_error().to_string())),
                    len => Ok(len as usize),
                }
            }
        }

        fn write(&mut self, buf: &[u8]) -> Result<usize, PtyError> {
            if self.closed {
                return Err(PtyError::Closed);
            }
            unsafe {
                match libc::write(self.master, buf.as_ptr() as *const libc::c_void, buf.len()) {
                    -1 => Err(PtyError::Write(std::io::Error::last_os_error().to_string())),
                    ret => Ok(ret as usize),
                }
            }
        }

        fn resize(&mut self, cols: u16, rows: u16) -> Result<(), PtyError> {
            use libc::ioctl;
            use libc::TIOCSWINSZ;
            use std::mem::MaybeUninit;

            unsafe {
                let mut winsize: MaybeUninit<libc::winsize> = MaybeUninit::uninit();
                let winsize_ptr = winsize.as_mut_ptr();
                (*winsize_ptr).ws_col = cols as libc::c_ushort;
                (*winsize_ptr).ws_row = rows as libc::c_ushort;
                let rc = ioctl(self.master, TIOCSWINSZ, winsize_ptr);
                if rc == -1 {
                    return Err(PtyError::Resize(
                        std::io::Error::last_os_error().to_string(),
                    ));
                }
                Ok(())
            }
        }

        fn is_closed(&self) -> bool {
            if self.closed {
                return true;
            }
            // Non-blocking check whether the child has exited.
            unsafe {
                let mut status: libc::c_int = 0;
                match libc::waitpid(self.pid as libc::pid_t, &mut status, libc::WNOHANG) {
                    0 => false, // still running
                    _ => true,  // exited
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use super::Pty;
    use super::PtyError;
    use std::io::Read as IoRead;
    use std::io::Write as IoWrite;

    /// Windows PTY implementation using the `conpty` crate.
    #[derive(Debug)]
    pub struct WindowsPty {
        process: conpty::Process,
        closed: bool,
    }

    impl WindowsPty {
        /// Spawn `command` with `args` inside a new PTY and return the master side.
        pub fn spawn(command: &str, args: &[&str]) -> Result<Box<dyn Pty>, PtyError> {
            let mut cmd = std::process::Command::new(command);
            for arg in args {
                cmd.arg(arg);
            }
            let process =
                conpty::Process::spawn(cmd).map_err(|e| PtyError::Spawn(e.to_string()))?;
            Ok(Box::new(WindowsPty {
                process,
                closed: false,
            }))
        }
    }

    impl Pty for WindowsPty {
        fn read(&mut self, buf: &mut [u8]) -> Result<usize, PtyError> {
            if self.closed {
                return Err(PtyError::Closed);
            }
            let mut reader = self
                .process
                .output()
                .map_err(|e| PtyError::Read(e.to_string()))?;
            IoRead::read(&mut reader, buf).map_err(|e| PtyError::Read(e.to_string()))
        }

        fn write(&mut self, buf: &[u8]) -> Result<usize, PtyError> {
            if self.closed {
                return Err(PtyError::Closed);
            }
            let mut writer = self
                .process
                .input()
                .map_err(|e| PtyError::Write(e.to_string()))?;
            IoWrite::write(&mut writer, buf).map_err(|e| PtyError::Write(e.to_string()))
        }

        fn resize(&mut self, cols: u16, rows: u16) -> Result<(), PtyError> {
            self.process
                .resize(cols as i16, rows as i16)
                .map_err(|e| PtyError::Resize(e.to_string()))
        }

        fn is_closed(&self) -> bool {
            self.closed || !self.process.is_alive()
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
compile_error!("ferrumterm-core only supports Linux and Windows");
