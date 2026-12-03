//! Session manager: named saved sessions with connect/disconnect lifecycle.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Error type for session manager operations.
#[derive(Debug, Error)]
pub enum ConnectError {
    #[error("session not found: {0}")]
    SessionNotFound(Uuid),
    #[error("already connected to a session: {0}")]
    AlreadyConnected(Uuid),
    #[error("connection failed: {0}")]
    ConnectionFailed(String),
}

/// A serializable saved session definition.
///
/// This is the in-memory representation mirrored in
/// [`crate::SessionConfig`] persistence via [`ferrumterm_settings::AppConfig`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionConfig {
    /// Unique session identifier.
    pub id: Uuid,
    /// Human-readable session name.
    pub name: String,
    /// Remote host.
    pub host: String,
    /// SSH port (1..=65535).
    pub port: u16,
    /// Remote user.
    pub user: String,
    /// Authentication hint (e.g. "password" or "key"), never the secret itself.
    pub auth_hint: String,
    /// User-defined tags.
    pub tags: Vec<String>,
    /// Folder the session belongs to.
    pub folder: String,
    /// Whether the SSH host key has been verified for this session.
    pub host_key_verified: bool,
}

/// Manages saved sessions and the active connection.
pub struct SessionManager {
    sessions: HashMap<Uuid, SessionConfig>,
    active: Option<Uuid>,
}

impl Default for SessionManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionManager {
    /// Create an empty session manager with no active session.
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
            active: None,
        }
    }

    /// Add a saved session. Replaces any existing session with the same id.
    pub fn add_session(&mut self, config: SessionConfig) {
        let id = config.id;
        self.sessions.insert(id, config);
    }

    /// Connect to the session with `id`, marking it active.
    ///
    /// Returns [`ConnectError::SessionNotFound`] when no such session exists,
    /// or [`ConnectError::AlreadyConnected`] when another session is active.
    pub fn connect(&mut self, id: Uuid) -> Result<(), ConnectError> {
        if !self.sessions.contains_key(&id) {
            return Err(ConnectError::SessionNotFound(id));
        }
        if let Some(active) = self.active {
            if active != id {
                return Err(ConnectError::AlreadyConnected(active));
            }
        }
        self.active = Some(id);
        Ok(())
    }

    /// Disconnect the session with `id`, clearing it if it was active.
    pub fn disconnect(&mut self, id: Uuid) {
        if self.active == Some(id) {
            self.active = None;
        }
    }

    /// Return all saved sessions.
    pub fn list_sessions(&self) -> Vec<&SessionConfig> {
        let mut sessions: Vec<&SessionConfig> = self.sessions.values().collect();
        sessions.sort_by(|a, b| a.name.cmp(&b.name));
        sessions
    }

    /// Return the id of the active session, if any.
    pub fn active_session(&self) -> Option<Uuid> {
        self.active
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn make_config(id: Uuid, name: &str) -> SessionConfig {
        SessionConfig {
            id,
            name: name.to_string(),
            host: "example.com".to_string(),
            port: 22,
            user: "alice".to_string(),
            auth_hint: "password".to_string(),
            tags: vec!["remote".to_string()],
            folder: "default".to_string(),
            host_key_verified: false,
        }
    }

    #[test]
    fn session_manager_add_and_list_sessions() {
        // Arrange
        let mut manager = SessionManager::new();
        let id1 = Uuid::new_v4();
        let id2 = Uuid::new_v4();
        manager.add_session(make_config(id1, "beta"));
        manager.add_session(make_config(id2, "alpha"));

        // Act
        let sessions = manager.list_sessions();

        // Assert: both sessions returned, sorted by name.
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[0].name, "alpha");
        assert_eq!(sessions[1].name, "beta");
    }

    #[test]
    fn session_manager_connect_unknown_id_returns_error() {
        // Arrange
        let mut manager = SessionManager::new();
        let id = Uuid::new_v4();
        manager.add_session(make_config(id, "test"));
        let unknown = Uuid::new_v4();

        // Act
        let err = manager.connect(unknown).unwrap_err();

        // Assert
        assert!(matches!(err, ConnectError::SessionNotFound(_)));
    }

    #[test]
    fn session_manager_connect_marks_active() {
        // Arrange
        let mut manager = SessionManager::new();
        let id = Uuid::new_v4();
        manager.add_session(make_config(id, "test"));

        // Act
        manager.connect(id).expect("connect should succeed");

        // Assert
        assert_eq!(manager.active_session(), Some(id));
    }

    #[test]
    fn session_manager_connect_when_already_active_returns_error() {
        // Arrange
        let mut manager = SessionManager::new();
        let id1 = Uuid::new_v4();
        let id2 = Uuid::new_v4();
        manager.add_session(make_config(id1, "one"));
        manager.add_session(make_config(id2, "two"));
        manager.connect(id1).expect("connect one");

        // Act
        let err = manager.connect(id2).unwrap_err();

        // Assert
        assert!(matches!(err, ConnectError::AlreadyConnected(_)));
        assert_eq!(manager.active_session(), Some(id1));
    }

    #[test]
    fn session_manager_disconnect_removes_active() {
        // Arrange
        let mut manager = SessionManager::new();
        let id = Uuid::new_v4();
        manager.add_session(make_config(id, "test"));
        manager.connect(id).expect("connect");
        assert_eq!(manager.active_session(), Some(id));

        // Act
        manager.disconnect(id);

        // Assert: active is cleared.
        assert_eq!(manager.active_session(), None);
    }

    #[test]
    fn session_manager_disconnect_unknown_is_noop() {
        // Arrange
        let mut manager = SessionManager::new();
        let id = Uuid::new_v4();
        let unknown = Uuid::new_v4();
        manager.add_session(make_config(id, "test"));

        // Act / Assert: no panic, active unchanged.
        manager.disconnect(unknown);
        assert_eq!(manager.active_session(), None);
    }
}
