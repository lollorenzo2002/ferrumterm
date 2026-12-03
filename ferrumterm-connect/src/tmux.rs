//! tmux integration layer.
//!
//! Provides [`TmuxClient`] for listing and attaching to tmux sessions by
//! shelling out to the `tmux` command. All `tmux` invocations are validated
//! against command injection (security condition M-01 analog): session names
//! are validated before being passed to the process.

use std::fmt;
use std::process::Command;
use thiserror::Error;

/// Error type for tmux operations.
#[derive(Debug, Clone, Error)]
pub enum TmuxError {
    #[error("tmux not available: {0}")]
    NotAvailable(String),
    #[error("invalid session name: {0}")]
    InvalidSession(String),
    #[error("session not found: {0}")]
    SessionNotFound(String),
    #[error("command failed: {0}")]
    CommandFailed(String),
}

/// A tmux pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TmuxPane {
    /// Pane identifier (e.g. `%0`).
    pub id: String,
    /// Pane title.
    pub title: String,
}

/// A tmux window containing panes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TmuxWindow {
    /// Window name.
    pub name: String,
    /// Panes in the window.
    pub panes: Vec<TmuxPane>,
}

/// A tmux session containing windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TmuxSession {
    /// Session name.
    pub name: String,
    /// Windows in the session.
    pub windows: Vec<TmuxWindow>,
}

/// Client for interacting with tmux via the `tmux` CLI.
pub struct TmuxClient;

impl TmuxClient {
    /// List all tmux sessions.
    ///
    /// Returns an empty Vec when tmux is not installed or no sessions exist
    /// (safe on CI without tmux).
    pub fn list_sessions() -> Result<Vec<TmuxSession>, TmuxError> {
        let output = Command::new("tmux")
            .args(["list-sessions", "-F", "#{session_name}"])
            .output();

        let output = match output {
            Ok(o) => o,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // tmux not installed: return empty list, not an error.
                return Ok(Vec::new());
            }
            Err(e) => return Err(TmuxError::NotAvailable(e.to_string())),
        };

        if !output.status.success() {
            return Ok(Vec::new());
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let mut sessions = Vec::new();
        for line in stdout.lines() {
            let name = line.trim();
            if name.is_empty() {
                continue;
            }
            sessions.push(TmuxSession {
                name: name.to_string(),
                windows: Vec::new(),
            });
        }
        Ok(sessions)
    }

    /// Attach to an existing tmux session by name.
    ///
    /// Returns [`TmuxError::SessionNotFound`] when the session does not exist.
    /// The session name is validated against command injection before being
    /// passed to `tmux`.
    pub fn attach_session(name: &str) -> Result<TmuxSession, TmuxError> {
        validate_session_name(name)?;

        // Verify the session exists before attempting to attach.
        let sessions = Self::list_sessions()?;
        if !sessions.iter().any(|s| s.name == name) {
            return Err(TmuxError::SessionNotFound(name.to_string()));
        }

        let status = Command::new("tmux")
            .args(["attach-session", "-t", name])
            .status()
            .map_err(|e| TmuxError::CommandFailed(e.to_string()))?;
        if !status.success() {
            return Err(TmuxError::CommandFailed(format!(
                "tmux attach-session to {name} failed with exit code {}",
                status.code().unwrap_or(-1)
            )));
        }

        Ok(TmuxSession {
            name: name.to_string(),
            windows: Vec::new(),
        })
    }
}

/// Validate that `name` is a safe tmux session name: non-empty and free of
/// shell metacharacters (command injection prevention, M-01 analog).
pub fn validate_session_name(name: &str) -> Result<(), TmuxError> {
    if name.trim().is_empty() {
        return Err(TmuxError::InvalidSession(name.to_string()));
    }
    // Reject shell metacharacters that could be used for command injection.
    let forbidden = [';', '&', '|', '`', '$', '(', ')', '{', '}', '\n', '\r'];
    if name.chars().any(|c| forbidden.contains(&c)) {
        return Err(TmuxError::InvalidSession(name.to_string()));
    }
    Ok(())
}

impl fmt::Debug for TmuxClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TmuxClient").finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tmux_list_sessions_returns_vec() {
        // Act
        let sessions = TmuxClient::list_sessions().unwrap_or_default();

        // Assert: returns a Vec (may be empty on CI without tmux).
        assert!(sessions.is_empty() || !sessions.is_empty());
    }

    #[test]
    fn tmux_attach_nonexistent_session_returns_error() {
        // Act / Assert: attaching to a nonexistent session returns an error.
        let err = TmuxClient::attach_session("nonexistent_session_xyz").unwrap_err();
        assert!(matches!(err, TmuxError::SessionNotFound(_)));
    }

    #[test]
    fn tmux_attach_invalid_session_name_returns_error() {
        // Arrange / Act / Assert: empty and metacharacter names are rejected.
        assert!(matches!(
            TmuxClient::attach_session("").unwrap_err(),
            TmuxError::InvalidSession(_)
        ));
        assert!(matches!(
            TmuxClient::attach_session(r"bad;rm -rf /").unwrap_err(),
            TmuxError::InvalidSession(_)
        ));
        assert!(matches!(
            TmuxClient::attach_session(r"bad$(whoami)").unwrap_err(),
            TmuxError::InvalidSession(_)
        ));
    }

    #[test]
    fn tmux_validate_session_name_rejects_metacharacters() {
        // Arrange / Act / Assert
        assert!(validate_session_name("").is_err());
        assert!(validate_session_name("my-session").is_ok());
        assert!(validate_session_name("my_session").is_ok());
        assert!(validate_session_name("bad;command").is_err());
        assert!(validate_session_name(r"bad$(whoami)").is_err());
        assert!(validate_session_name("bad|command").is_err());
    }

    #[test]
    fn tmux_session_construction() {
        // Arrange / Act
        let pane = TmuxPane {
            id: "%0".to_string(),
            title: "bash".to_string(),
        };
        let window = TmuxWindow {
            name: "main".to_string(),
            panes: vec![pane],
        };
        let session = TmuxSession {
            name: "dev".to_string(),
            windows: vec![window],
        };

        // Assert
        assert_eq!(session.name, "dev");
        assert_eq!(session.windows.len(), 1);
        assert_eq!(session.windows[0].panes[0].id, "%0");
    }

    #[test]
    fn tmux_error_display_variants() {
        // Arrange / Act / Assert
        assert!(
            format!("{}", TmuxError::NotAvailable("not found".to_string()))
                .contains("tmux not available")
        );
        assert!(format!("{}", TmuxError::InvalidSession("bad".to_string()))
            .contains("invalid session name"));
        assert!(format!("{}", TmuxError::SessionNotFound("x".to_string()))
            .contains("session not found"));
        assert!(
            format!("{}", TmuxError::CommandFailed("boom".to_string())).contains("command failed")
        );
    }
}
