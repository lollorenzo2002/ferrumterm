//! PTY session abstraction.
//!
//! Defines the `PtySession` trait and platform-specific implementations.
//! Linux uses raw `libc` PTY calls; Windows (ConPTY) is a stub for Phase 3.

#![allow(dead_code)]

use anyhow::Result;
#[cfg(target_os = "linux")]
use std::fs::File;
use std::os::raw::c_int;
#[cfg(target_os = "linux")]
use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;

pub type RawFd = c_int;

/// A pseudo-terminal session.
///
/// Spawns a shell (or other program) connected to a PTY, allowing byte-level
/// input/output and window-size changes.
pub trait PtySession: Send {
    /// Spawn `shell` with `cwd` and `env` inside a new PTY.
    #[allow(dead_code)]
    fn spawn(&mut self, shell: &str, cwd: Option<&str>, env: &[(String, String)]) -> Result<()>;
    /// Read available output bytes from the PTY master side.
    /// Returns `Ok(None)` when no data is currently available (non-blocking).
    fn read_output(&mut self) -> Result<Option<Vec<u8>>>;
    /// Write `input` bytes to the PTY master side (e.g. keystrokes).
    #[allow(dead_code)]
    fn write_input(&mut self, input: &[u8]) -> Result<()>;
    /// Resize the PTY window to `cols` x `rows`.
    #[allow(dead_code)]
    fn resize(&mut self, cols: u16, rows: u16) -> Result<()>;
    /// Return the exit status if the child process has terminated.
    #[allow(dead_code)]
    fn exit_status(&mut self) -> Result<Option<ExitStatus>>;
    /// The raw master file descriptor (useful for polling/select).
    #[allow(dead_code)]
    fn master_fd(&self) -> Option<RawFd>;
}

/// Factory for creating platform-specific PTY sessions.
pub fn new_pty_session() -> Box<dyn PtySession> {
    #[cfg(target_os = "linux")]
    return Box::new(linux::LinuxPty::new());

    #[cfg(not(target_os = "linux"))]
    return Box::new(stub::StubPty);
}

/// Linux PTY implementation using raw `libc` PTY calls.
#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::ffi::CString;
    use std::io::{Read, Write};
    use std::os::unix::io::{AsRawFd, FromRawFd};
    use std::process::ExitStatus;
    use std::sync::atomic::{AtomicBool, Ordering};

    pub(super) struct LinuxPty {
        master: Option<File>,
        pid: Option<u32>,
        running: AtomicBool,
    }

    #[cfg(target_os = "linux")]
    impl LinuxPty {
        pub(super) fn new() -> Self {
            Self {
                master: None,
                pid: None,
                running: AtomicBool::new(false),
            }
        }
    }

    #[cfg(target_os = "linux")]
    impl PtySession for LinuxPty {
        fn spawn(
            &mut self,
            shell: &str,
            cwd: Option<&str>,
            env: &[(String, String)],
        ) -> Result<()> {
            unsafe { spawn_pty(shell, cwd, env, self) }
        }

        fn read_output(&mut self) -> Result<Option<Vec<u8>>> {
            let master = self
                .master
                .as_mut()
                .ok_or_else(|| anyhow::anyhow!("PTY not spawned"))?;
            let mut buf = [0u8; 4096];
            match master.read(&mut buf) {
                Ok(0) => Ok(None), // EOF
                Ok(n) => Ok(Some(buf[..n].to_vec())),
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
                Err(e) => Err(anyhow::anyhow!(e).context("read PTY output")),
            }
        }

        fn write_input(&mut self, input: &[u8]) -> Result<()> {
            let master = self
                .master
                .as_mut()
                .ok_or_else(|| anyhow::anyhow!("PTY not spawned"))?;
            master.write_all(input)?;
            Ok(())
        }

        fn resize(&mut self, cols: u16, rows: u16) -> Result<()> {
            let master = self
                .master
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("PTY not spawned"))?;
            pty_resize(master.as_raw_fd(), cols, rows)
        }

        fn exit_status(&mut self) -> Result<Option<ExitStatus>> {
            // Non-blocking waitpid on the child PID.
            let pid = self.pid.ok_or_else(|| anyhow::anyhow!("PTY not spawned"))?;
            let mut status: c_int = 0;
            let ret = unsafe { libc::waitpid(pid as libc::pid_t, &mut status, libc::WNOHANG) };
            match ret {
                0 => Ok(None), // still running
                p if p > 0 => Ok(Some(ExitStatus::from_raw(status))),
                _ => Err(anyhow::anyhow!(
                    "waitpid failed: {}",
                    std::io::Error::last_os_error()
                )),
            }
        }

        fn master_fd(&self) -> Option<RawFd> {
            self.master.as_ref().map(|f| f.as_raw_fd())
        }
    }

    /// Fork a new PTY and set up the child process.
    ///
    /// Called from the parent process; the child process execs `shell` and
    /// never returns.
    unsafe fn spawn_pty(
        shell: &str,
        cwd: Option<&str>,
        env: &[(String, String)],
        pty: &mut LinuxPty,
    ) -> Result<()> {
        // Open /dev/ptmx for the master side.
        let master_fd = libc::open(
            CString::new("/dev/ptmx").unwrap().as_ptr(),
            libc::O_RDWR | libc::O_NONBLOCK,
        );
        if master_fd < 0 {
            return Err(anyhow::anyhow!(
                "open /dev/ptmx failed: {}",
                std::io::Error::last_os_error()
            ));
        }

        // Grant access to the slave, unlock it, get its name.
        if libc::grantpt(master_fd) != 0 {
            libc::close(master_fd);
            return Err(anyhow::anyhow!(
                "grantpt failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        if libc::unlockpt(master_fd) != 0 {
            libc::close(master_fd);
            return Err(anyhow::anyhow!(
                "unlockpt failed: {}",
                std::io::Error::last_os_error()
            ));
        }

        let slave_name = libc::ptsname(master_fd);
        if slave_name.is_null() {
            libc::close(master_fd);
            return Err(anyhow::anyhow!(
                "ptsname failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let slave_name_c = std::ffi::CStr::from_ptr(slave_name)
            .to_string_lossy()
            .into_owned();

        // Fork.
        match libc::fork() {
            -1 => {
                libc::close(master_fd);
                Err(anyhow::anyhow!(
                    "fork failed: {}",
                    std::io::Error::last_os_error()
                ))
            }
            0 => {
                // Child process.
                libc::close(master_fd);

                let slave_fd =
                    libc::open(slave_name_c.as_ptr() as *const libc::c_char, libc::O_RDWR);
                if slave_fd < 0 {
                    std::process::exit(1);
                }

                // Connect slave to stdin/stdout/stderr.
                libc::dup2(slave_fd, libc::STDIN_FILENO);
                libc::dup2(slave_fd, libc::STDOUT_FILENO);
                libc::dup2(slave_fd, libc::STDERR_FILENO);
                if slave_fd > libc::STDERR_FILENO {
                    libc::close(slave_fd);
                }

                // Create a new session so we have our own controlling terminal.
                libc::setsid();

                // Set working directory.
                if let Some(dir) = cwd {
                    let c_dir =
                        CString::new(dir).map_err(|e| anyhow::anyhow!("invalid cwd: {}", e))?;
                    if libc::chdir(c_dir.as_ptr()) != 0 {
                        // Non-fatal; continue anyway.
                    }
                }

                // Set environment variables.
                for (k, v) in env {
                    let c_k = CString::new(k.as_str())
                        .map_err(|e| anyhow::anyhow!("invalid env key: {}", e))?;
                    let c_v = CString::new(v.as_str())
                        .map_err(|e| anyhow::anyhow!("invalid env val: {}", e))?;
                    libc::setenv(c_k.as_ptr(), c_v.as_ptr(), 1);
                }

                // Exec the shell.
                let c_shell =
                    CString::new(shell).map_err(|e| anyhow::anyhow!("invalid shell: {}", e))?;
                let args: Vec<*const libc::c_char> = vec![c_shell.as_ptr(), std::ptr::null()];
                libc::execvp(c_shell.as_ptr(), args.as_ptr());
                std::process::exit(1); // execvp only returns on error
            }
            pid => {
                // Parent process.
                let child_pid = pid as u32;

                let master = File::from_raw_fd(master_fd);

                pty.master = Some(master);
                pty.pid = Some(child_pid);
                pty.running.store(true, Ordering::SeqCst);

                Ok(())
            }
        }
    }

    fn pty_resize(fd: RawFd, cols: u16, rows: u16) -> Result<()> {
        #[repr(C)]
        struct Winsize {
            ws_row: u16,
            ws_col: u16,
            ws_xpixel: u16,
            ws_ypixel: u16,
        }
        let ws = Winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let ret =
            unsafe { libc::ioctl(fd, libc::TIOCSWINSZ, &ws as *const _ as *mut libc::c_void) };
        if ret == 0 {
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "TIOCSWINSZ failed: {}",
                std::io::Error::last_os_error()
            ))
        }
    }
}

/// Stub PTY for non-Linux platforms (Windows ConPTY in Phase 3).
#[cfg(not(target_os = "linux"))]
mod stub {
    use super::*;
    use std::process::ExitStatus;

    pub(super) struct StubPty;

    impl PtySession for StubPty {
        fn spawn(
            &mut self,
            _shell: &str,
            _cwd: Option<&str>,
            _env: &[(String, String)],
        ) -> Result<()> {
            Err(anyhow::anyhow!("PTY not yet implemented on this platform"))
        }
        fn read_output(&mut self) -> Result<Option<Vec<u8>>> {
            Ok(None)
        }
        fn write_input(&mut self, _input: &[u8]) -> Result<()> {
            Err(anyhow::anyhow!("PTY not yet implemented on this platform"))
        }
        fn resize(&mut self, _cols: u16, _rows: u16) -> Result<()> {
            Err(anyhow::anyhow!("PTY not yet implemented on this platform"))
        }
        fn exit_status(&mut self) -> Result<Option<ExitStatus>> {
            Ok(None)
        }
        fn master_fd(&self) -> Option<RawFd> {
            None
        }
    }
}
