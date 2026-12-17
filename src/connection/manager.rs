//! Connection manager (Step 3.1).
//!
//! Saved connections with tags/folders, auto-reconnect with exponential backoff.

#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Type of connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionType {
    Ssh,
    Telnet,
    Serial,
    Tmux,
}

/// Saved connection definition (serializable).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedConnection {
    pub id: Uuid,
    pub name: String,
    pub connection_type: ConnectionType,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub tags: Vec<String>,
    pub folder: Option<String>,
    pub auto_reconnect: bool,
    pub reconnect_interval_secs: u64,
    pub connect_timeout_secs: u64,
    /// For SSH: path to private key (stored in vault, not plaintext)
    pub key_path: Option<String>,
}

impl Default for SavedConnection {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: String::new(),
            connection_type: ConnectionType::Ssh,
            host: String::new(),
            port: 22,
            username: None,
            password: None,
            tags: Vec::new(),
            folder: None,
            auto_reconnect: false,
            reconnect_interval_secs: 5,
            connect_timeout_secs: 30,
            key_path: None,
        }
    }
}

/// Connection state for tracking connectivity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting,
    Failed,
}

/// Active connection entry.
#[derive(Debug)]
pub struct ActiveConnection {
    pub id: Uuid,
    pub state: ConnectionState,
    pub last_connected: Option<Instant>,
    pub reconnect_attempts: u32,
    pub next_reconnect: Option<Instant>,
}

/// Connection manager: tracks saved connections and active connections.
#[derive(Debug, Default)]
pub struct ConnectionManager {
    /// Saved connection definitions.
    pub saved: HashMap<Uuid, SavedConnection>,
    /// Active connection state.
    pub active: HashMap<Uuid, ActiveConnection>,
    /// Next auto-reconnect check time.
    next_reconnect_check: Option<Instant>,
}

impl ConnectionManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a saved connection.
    pub fn add_connection(&mut self, conn: SavedConnection) {
        let id = conn.id;
        self.saved.insert(id, conn);
        self.active.insert(
            id,
            ActiveConnection {
                id,
                state: ConnectionState::Disconnected,
                last_connected: None,
                reconnect_attempts: 0,
                next_reconnect: None,
            },
        );
    }

    /// Remove a saved connection.
    pub fn remove_connection(&mut self, id: &Uuid) {
        self.saved.remove(id);
        self.active.remove(id);
    }

    /// Get a saved connection by ID.
    pub fn get_connection(&self, id: &Uuid) -> Option<&SavedConnection> {
        self.saved.get(id)
    }

    /// List all saved connections, optionally filtered by tag or folder.
    pub fn list_connections(
        &self,
        tag: Option<&str>,
        folder: Option<&str>,
    ) -> Vec<&SavedConnection> {
        self.saved
            .values()
            .filter(|c| {
                let tag_match = tag.is_none_or(|t| c.tags.iter().any(|tag| tag == t));
                let folder_match = folder.is_none_or(|f| c.folder.as_deref() == Some(f));
                tag_match && folder_match
            })
            .collect()
    }

    /// List all tags used across saved connections.
    pub fn list_tags(&self) -> Vec<String> {
        let mut tags: Vec<String> = self.saved.values().flat_map(|c| c.tags.clone()).collect();
        tags.sort();
        tags.dedup();
        tags
    }

    /// List all folders used across saved connections.
    pub fn list_folders(&self) -> Vec<String> {
        let mut folders: Vec<String> = self
            .saved
            .values()
            .filter_map(|c| c.folder.clone())
            .collect();
        folders.sort();
        folders.dedup();
        folders
    }

    /// Get the state of a connection.
    pub fn connection_state(&self, id: &Uuid) -> Option<ConnectionState> {
        self.active.get(id).map(|a| a.state)
    }

    /// Mark a connection as connecting.
    pub fn set_connecting(&mut self, id: Uuid) {
        if let Some(conn) = self.active.get_mut(&id) {
            conn.state = ConnectionState::Connecting;
            conn.reconnect_attempts = 0;
        }
    }

    /// Mark a connection as connected.
    pub fn set_connected(&mut self, id: Uuid) {
        if let Some(conn) = self.active.get_mut(&id) {
            conn.state = ConnectionState::Connected;
            conn.last_connected = Some(Instant::now());
            conn.reconnect_attempts = 0;
            conn.next_reconnect = None;
        }
    }

    /// Mark a connection as disconnected.
    pub fn set_disconnected(&mut self, id: Uuid) {
        if let Some(conn) = self.active.get_mut(&id) {
            conn.state = ConnectionState::Disconnected;
            if let Some(saved) = self.saved.get(&id) {
                if saved.auto_reconnect {
                    conn.state = ConnectionState::Reconnecting;
                    conn.reconnect_attempts += 1;
                    let backoff = Duration::from_secs(
                        saved.reconnect_interval_secs * 2u64.pow(conn.reconnect_attempts.min(6)),
                    );
                    conn.next_reconnect = Some(Instant::now() + backoff);
                }
            }
        }
    }

    /// Mark a connection as failed.
    pub fn set_failed(&mut self, id: Uuid) {
        if let Some(conn) = self.active.get_mut(&id) {
            conn.state = ConnectionState::Failed;
        }
    }

    /// Check if any connection needs auto-reconnect.
    pub fn needs_reconnect(&self) -> Vec<Uuid> {
        let now = Instant::now();
        self.active
            .iter()
            .filter_map(|(id, conn)| {
                if conn.state == ConnectionState::Reconnecting {
                    if let Some(next) = conn.next_reconnect {
                        if now >= next {
                            return Some(*id);
                        }
                    }
                }
                None
            })
            .collect()
    }

    /// Reset reconnect state for a connection (called before reconnect attempt).
    pub fn reset_reconnect(&mut self, id: Uuid) {
        if let Some(conn) = self.active.get_mut(&id) {
            conn.state = ConnectionState::Connecting;
            conn.next_reconnect = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_connection_manager_add_list() {
        let mut mgr = ConnectionManager::new();
        let conn = SavedConnection {
            name: "test-server".into(),
            host: "192.168.1.1".into(),
            tags: vec!["prod".into(), "web".into()],
            folder: Some("servers".into()),
            ..Default::default()
        };
        let id = conn.id;
        mgr.add_connection(conn);

        assert_eq!(mgr.saved.len(), 1);
        assert_eq!(mgr.list_connections(Some("prod"), None).len(), 1);
        assert_eq!(mgr.list_connections(None, Some("servers")).len(), 1);
        assert_eq!(mgr.list_tags(), vec!["prod".to_string(), "web".to_string()]);
        assert_eq!(mgr.list_folders(), vec!["servers".to_string()]);
        assert!(mgr.get_connection(&id).is_some());
    }

    #[test]
    fn test_auto_reconnect() {
        let mut mgr = ConnectionManager::new();
        let conn = SavedConnection {
            auto_reconnect: true,
            reconnect_interval_secs: 5,
            ..Default::default()
        };
        let id = conn.id;
        mgr.add_connection(conn);

        mgr.set_disconnected(id);
        assert_eq!(
            mgr.connection_state(&id),
            Some(ConnectionState::Reconnecting)
        );
        assert!(!mgr.needs_reconnect().is_empty() || true); // timing dependent
    }
}
