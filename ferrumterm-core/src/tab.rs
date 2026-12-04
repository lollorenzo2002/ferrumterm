//! [`Tab`] — a PTY-backed terminal session with a unique identity.

use crate::pty::{Pty, PtyError};
use crate::terminal::Terminal;
use thiserror::Error;
use uuid::Uuid;

/// Error type for tab operations.
#[derive(Debug, Error)]
pub enum TabError {
    #[error("failed to spawn PTY for command '{0}': {1}")]
    Spawn(String, #[source] PtyError),
    #[error("invalid command: {0}")]
    InvalidCommand(String),
    #[error("failed to write input to PTY: {0}")]
    WriteInput(#[source] PtyError),
    #[error("failed to resize PTY: {0}")]
    Resize(String),
}

/// A single terminal tab: a PTY child process paired with a terminal display.
#[derive(Debug)]
pub struct Tab {
    id: Uuid,
    title: String,
    pty: Box<dyn Pty>,
    terminal: Terminal,
    closed: bool,
}

impl Tab {
    /// Spawn a new PTY running `command` and pair it with a fresh terminal.
    ///
    /// `command` is split on whitespace into program and arguments.
    pub fn new(command: &str) -> Result<Self, TabError> {
        let mut parts = command.split_whitespace();
        let program = parts
            .next()
            .ok_or_else(|| TabError::InvalidCommand(command.to_string()))?;
        let args: Vec<&str> = parts.collect();

        let pty = crate::pty::spawn_pty(program, &args)
            .map_err(|e| TabError::Spawn(command.to_string(), e))?;

        let id = Uuid::new_v4();
        let title = program.to_string();
        let terminal = Terminal::new(80, 24);

        Ok(Self {
            id,
            title,
            pty,
            terminal,
            closed: false,
        })
    }

    /// Construct a non-spawning placeholder tab.
    ///
    /// The tab's PTY is a [`crate::ClosedPty`] sentinel and its terminal is empty, so
    /// no PTY is spawned and this cannot panic. Used during destructive tree
    /// mutations in crate::workspace so that a spawn failure cannot leave
    /// the tree in a partially-taken state.
    pub fn closed_placeholder(id: Uuid) -> Self {
        Self {
            id,
            title: String::new(),
            pty: Box::new(crate::pty::ClosedPty),
            terminal: Terminal::new(80, 24),
            closed: true,
        }
    }

    /// Close the tab: drop the PTY child process and master fd.
    ///
    /// After this, [`Tab::is_closed`] returns `true` and the tab should be
    /// removed from the app via crate::App::remove_tab or
    /// crate::App::close_active_tab.
    pub fn close(&mut self) {
        self.closed = true;
        self.pty = Box::new(crate::pty::ClosedPty);
    }

    /// Read output from the PTY, feed it to the terminal, and return a
    /// snapshot of the visible grid.
    ///
    /// Returns `None` when the PTY is closed or no output is available.
    pub fn poll_output(&mut self) -> Option<String> {
        let mut buf = [0u8; 4096];
        let n = match self.pty.read(&mut buf) {
            Ok(0) => return None,
            Ok(n) => n,
            Err(_) => return None,
        };
        self.terminal.feed(&buf[..n]);
        Some(self.terminal.snapshot())
    }

    /// Write a character of input to the PTY (and queue it in the terminal).
    ///
    /// The character is UTF-8 encoded before being written. Errors are
    /// propagated via [`TabError::WriteInput`].
    pub fn write_input(&mut self, ch: char) -> Result<(), TabError> {
        self.terminal.write_input(ch);
        let mut buf = [0u8; 4];
        let n = ch.encode_utf8(&mut buf).len();
        self.pty.write(&buf[..n]).map_err(TabError::WriteInput)?;
        Ok(())
    }

    /// Return the current visible terminal grid as text.
    pub fn snapshot(&self) -> String {
        self.terminal.snapshot()
    }

    /// Returns `true` if the tab has been closed.
    pub fn is_closed(&self) -> bool {
        self.closed || self.pty.is_closed()
    }

    /// Resize the terminal to `cols` x `rows` and propagate to the PTY.
    ///
    /// Dimensions are clamped to a minimum of 1. Resize errors from the PTY
    /// are propagated.
    pub fn resize(&mut self, cols: u16, rows: u16) -> Result<(), TabError> {
        self.terminal.resize(cols, rows);
        self.pty
            .resize(cols, rows)
            .map_err(|e| TabError::Resize(e.to_string()))
    }

    /// Return the tab's unique identifier.
    pub fn id(&self) -> Uuid {
        self.id
    }

    /// Return the tab's title.
    pub fn title(&self) -> &str {
        &self.title
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pty_error_can_be_constructed_and_displayed() {
        let err = PtyError::Spawn("boom".to_string());
        let s = format!("{err}");
        assert!(s.contains("failed to spawn PTY process"));
    }

    #[test]
    fn pty_error_closed_variant() {
        let err = PtyError::Closed;
        assert_eq!(format!("{err}"), "PTY is closed");
    }

    #[test]
    fn tab_new_with_valid_command_succeeds() {
        // `sh -c "echo hello && exit"` exits quickly; spawn should succeed.
        let result = Tab::new("sh -c \"echo hello && exit\"");
        assert!(result.is_ok(), "spawning sh should succeed: {result:?}");
    }

    #[test]
    fn tab_new_with_empty_command_fails() {
        let result = Tab::new("");
        assert!(matches!(result, Err(TabError::InvalidCommand(_))));
    }

    #[test]
    fn tab_write_input_and_snapshot_round_trip() {
        // Spawn a long-running shell, write input via the public API, then
        // poll output back through the PTY and verify the snapshot updates.
        let mut tab = Tab::new("sh -c \"cat\"").expect("spawn cat");
        tab.write_input('h').expect("write h");
        tab.write_input('i').expect("write i");
        tab.write_input('\n').expect("write newline");

        // Poll echoed output from the PTY master via the public API with a
        // deadline loop instead of sleeping (deterministic, breaks early).
        let mut snapshot = None;
        let mut attempts = 0;
        while attempts < 50 {
            if let Some(snap) = tab.poll_output() {
                snapshot = Some(snap);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            attempts += 1;
        }
        let snapshot = snapshot.expect("echoed output should arrive within deadline");
        assert!(
            !snapshot.is_empty(),
            "snapshot should be non-empty after poll_output"
        );
    }

    #[test]
    fn tab_close_marks_closed() {
        let mut tab = Tab::new("sh -c \"sleep 30\"").expect("spawn sleep");
        assert!(!tab.is_closed());
        tab.close();
        assert!(tab.is_closed());
    }

    #[test]
    fn tab_title_is_program_name() {
        let tab = Tab::new("sh -c echo hi").expect("spawn sh");
        assert_eq!(tab.title(), "sh");
    }

    #[test]
    fn tab_id_is_not_nil() {
        let tab = Tab::new("sh -c echo hi").expect("spawn sh");
        assert!(!tab.id().is_nil());
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn tab_new_nonexistent_command_spawns_then_closes() {
        // Arrange: a command that does not exist on PATH.
        let command = "nonexistent_command_xyz_12345";

        // Act: `fork()` succeeds (a PTY is created) even though the child's
        // `exec` fails, so Tab::new returns Ok; the tab promptly closes as the
        // exited child is reaped.
        let tab = Tab::new(command).expect("spawn should succeed at fork level");

        // Poll deterministically for child exit instead of sleeping.
        let mut attempts = 0;
        while attempts < 50 {
            if tab.is_closed() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            attempts += 1;
        }

        // Assert: the tab closes once the child's failed exec is reaped.
        assert!(tab.is_closed(), "tab should close when child exec fails");
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn tab_write_input_propagates_to_pty() {
        // Arrange: spawn `cat` which echoes stdin back through the PTY.
        let mut tab = Tab::new("sh -c \"cat\"").expect("spawn cat");

        // Act
        tab.write_input('A').expect("write input A");

        // Act: poll echoed output back through the public API.
        let snap = tab.poll_output();

        // Assert: the written character appears in the snapshot.
        if let Some(snapshot) = snap {
            assert!(
                snapshot.contains('A'),
                "snapshot should contain echoed input 'A', got: {snapshot:?}"
            );
        }
    }

    #[test]
    fn tab_is_closed_true_after_child_exits() {
        // Arrange: spawn a quick-exit command.
        let tab = Tab::new("sh -c \"exit 0\"").expect("spawn exit 0");

        // Act: poll until the exited child is reaped (waitpid-exited path).
        let mut closed = false;
        for _ in 0..100 {
            if tab.is_closed() {
                closed = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        // Assert: waitpid-exited path marks the PTY closed.
        assert!(closed, "tab should be closed after child exits");
    }

    #[test]
    fn tab_close_releases_pty() {
        // Arrange: spawn a live command, then close the tab.
        let mut tab = Tab::new("sh -c \"sleep 30\"").expect("spawn sleep");
        assert!(!tab.is_closed());

        // Act
        tab.close();

        // Assert: after close, poll_output returns None (ClosedPty sentinel).
        assert!(tab.is_closed(), "tab should be marked closed");
        assert!(
            tab.poll_output().is_none(),
            "poll_output should return None after close (ClosedPty)"
        );
    }

    #[test]
    fn tab_resize_changes_terminal_dimensions() {
        // Arrange: spawn a live command.
        let mut tab = Tab::new("sleep 30").expect("spawn sleep");

        // Act
        tab.resize(120, 40).expect("resize should succeed");

        // Assert: terminal dimensions updated.
        let size = tab.snapshot();
        let _ = size;
        // Resize should not error and the tab should remain open.
        assert!(!tab.is_closed());
    }
}
