//! [`AppConfig`] — persistent application configuration serialized to TOML.
//!
//! The configuration holds a list of workspaces and the index of the active
//! workspace. Workspaces are serialized as a tree of pane configs (leaf tabs
//! with their id and title, plus horizontal/vertical split nodes).

use std::fs;
use std::path::{Path, PathBuf};

use dirs::config_dir;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Error type for configuration operations.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("config directory not available")]
    ConfigDirUnavailable,
    #[error("IO error: {0}")]
    Io(#[source] std::io::Error),
    #[error("TOML serialization error: {0}")]
    Toml(#[source] toml::ser::Error),
    #[error("TOML deserialization error: {0}")]
    TomlDe(#[source] toml::de::Error),
}

/// A serializable pane configuration node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaneConfig {
    /// A leaf tab with its identity and title.
    Leaf { id: Uuid, title: String },
    /// Two child panes stacked left-to-right.
    Horizontal([Box<PaneConfig>; 2]),
    /// Two child panes stacked top-to-bottom.
    Vertical([Box<PaneConfig>; 2]),
}

/// A serializable workspace configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceConfig {
    /// The root pane tree, or `None` for an empty workspace.
    pub root: Option<PaneConfig>,
    /// Path of child indices to the focused pane.
    pub focused_path: Vec<usize>,
}

/// A serializable saved session definition.
///
/// Mirrors [`ferrumterm_connect::session::SessionConfig`] but is kept
/// independent here so the settings crate does not depend on the connect
/// crate. Secrets (passwords, passphrases, private keys) are never stored in
/// this config — only an `auth_hint` describing the auth method.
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
}

/// The top-level application configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    /// All saved workspaces.
    pub workspaces: Vec<WorkspaceConfig>,
    /// Index of the active workspace.
    pub active_workspace: usize,
    /// All saved SSH sessions.
    pub sessions: Vec<SessionConfig>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            workspaces: vec![WorkspaceConfig::empty()],
            active_workspace: 0,
            sessions: Vec::new(),
        }
    }
}

impl WorkspaceConfig {
    /// Create an empty workspace config (no root pane).
    pub fn empty() -> Self {
        Self {
            root: None,
            focused_path: Vec::new(),
        }
    }

    /// Create a workspace config with a single leaf tab.
    pub fn single(id: Uuid, title: String) -> Self {
        Self {
            root: Some(PaneConfig::Leaf { id, title }),
            focused_path: Vec::new(),
        }
    }
}

impl AppConfig {
    /// Return the path to the application configuration file.
    fn config_path() -> Result<PathBuf, ConfigError> {
        let mut path = config_dir().ok_or(ConfigError::ConfigDirUnavailable)?;
        path.push("ferrumterm");
        fs::create_dir_all(&path).map_err(ConfigError::Io)?;
        path.push("config.toml");
        Ok(path)
    }

    /// Load the configuration from disk, returning the default if no file
    /// exists.
    pub fn load() -> Result<Self, ConfigError> {
        let path = Self::config_path()?;
        Self::load_from(&path)
    }

    /// Load the configuration from `path`, returning the default if no file
    /// exists there.
    pub fn load_from(path: &Path) -> Result<Self, ConfigError> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let contents = fs::read_to_string(path).map_err(ConfigError::Io)?;
        let config: AppConfig = toml::from_str(&contents).map_err(ConfigError::TomlDe)?;
        Ok(config)
    }

    /// Save the configuration to disk.
    pub fn save(&self) -> Result<(), ConfigError> {
        let path = Self::config_path()?;
        self.save_to(&path)
    }

    /// Save the configuration to `path`.
    pub fn save_to(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(ConfigError::Io)?;
        }
        let contents = toml::to_string(self).map_err(ConfigError::Toml)?;
        fs::write(path, contents).map_err(ConfigError::Io)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, process};
    use uuid::Uuid;

    fn test_temp_dir() -> PathBuf {
        env::temp_dir().join(format!("ferrumterm-test-{}", process::id()))
    }

    #[test]
    fn app_config_save_and_load_round_trip() {
        // Arrange
        let id = Uuid::new_v4();
        let mut config = AppConfig::default();
        config
            .workspaces
            .push(WorkspaceConfig::single(id, "test-tab".to_string()));
        config.active_workspace = 1;

        // Act: save to a temp location by overriding the path via direct
        // TOML round-trip (load/save use the real config dir).
        let toml_string = toml::to_string(&config).expect("serialize to toml");
        let loaded: AppConfig = toml::from_str(&toml_string).expect("deserialize from toml");

        // Assert
        assert_eq!(config, loaded);
        assert_eq!(loaded.workspaces.len(), 2);
        assert_eq!(loaded.active_workspace, 1);
        if let Some(PaneConfig::Leaf { id: leaf_id, .. }) = &loaded.workspaces[1].root {
            assert_eq!(*leaf_id, id);
        } else {
            panic!("expected a leaf pane config");
        }
    }

    #[test]
    fn app_config_load_returns_default_when_no_config_file_exists() {
        // Arrange: a path in the temp dir where no config file exists.
        let path = test_temp_dir().join("nonexistent-config.toml");

        // Act
        let config = AppConfig::load_from(&path).expect("load from missing file");

        // Assert: load returns the default config.
        assert_eq!(config, AppConfig::default());
        assert_eq!(config.workspaces.len(), 1);
        assert_eq!(config.active_workspace, 0);
    }

    #[test]
    fn app_config_save_then_load_file_io_round_trip() {
        // Arrange
        let id = Uuid::new_v4();
        let mut config = AppConfig::default();
        config
            .workspaces
            .push(WorkspaceConfig::single(id, "saved-tab".to_string()));
        config.active_workspace = 1;
        let path = test_temp_dir().join("config-round-trip.toml");

        // Act: save to disk, then load back from disk.
        config.save_to(&path).expect("save config to temp file");
        let loaded = AppConfig::load_from(&path).expect("load config from temp file");

        // Assert: persisted state survives the save/load cycle.
        assert_eq!(config, loaded);
        assert_eq!(loaded.workspaces.len(), 2);
        assert_eq!(loaded.active_workspace, 1);
        if let Some(PaneConfig::Leaf { id: leaf_id, .. }) = &loaded.workspaces[1].root {
            assert_eq!(*leaf_id, id);
        } else {
            panic!("expected a leaf pane config");
        }

        // Clean up the temp file.
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn app_config_round_trip_with_split_workspace_config() {
        // Arrange: a workspace config tree with Horizontal/Vertical split nodes.
        let leaf_id = Uuid::new_v4();
        let root = Some(PaneConfig::Horizontal([
            Box::new(PaneConfig::Leaf {
                id: leaf_id,
                title: "left".to_string(),
            }),
            Box::new(PaneConfig::Vertical([
                Box::new(PaneConfig::Leaf {
                    id: Uuid::new_v4(),
                    title: "top-right".to_string(),
                }),
                Box::new(PaneConfig::Leaf {
                    id: Uuid::new_v4(),
                    title: "bottom-right".to_string(),
                }),
            ])),
        ]));
        let config = AppConfig {
            workspaces: vec![WorkspaceConfig {
                root,
                focused_path: vec![1, 0],
            }],
            active_workspace: 0,
            sessions: Vec::new(),
        };
        let path = test_temp_dir().join("config-split-round-trip.toml");

        // Act: save to disk, then load back from disk.
        config
            .save_to(&path)
            .expect("save split config to temp file");
        let loaded = AppConfig::load_from(&path).expect("load split config from temp file");

        // Assert: split tree structure and focused path survive round-trip.
        assert_eq!(config, loaded);
        assert_eq!(loaded.workspaces.len(), 1);
        assert_eq!(loaded.active_workspace, 0);
        let loaded_root = &loaded.workspaces[0].root;
        assert!(matches!(loaded_root, Some(PaneConfig::Horizontal([_, _]))));
        assert_eq!(loaded.workspaces[0].focused_path, vec![1, 0]);

        // Clean up the temp file.
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn config_error_io_variant_display_message() {
        // Arrange
        let io_error = std::io::Error::new(std::io::ErrorKind::NotFound, "no such file");
        let err = ConfigError::Io(io_error);

        // Act
        let message = format!("{err}");

        // Assert: the Display impl wraps the underlying IO error.
        assert!(message.contains("IO error:"));
        assert!(message.contains("no such file"));
    }

    #[test]
    fn app_config_default_has_one_empty_workspace() {
        // Act
        let config = AppConfig::default();

        // Assert
        assert_eq!(config.workspaces.len(), 1);
        assert_eq!(config.active_workspace, 0);
        assert!(config.workspaces[0].root.is_none());
    }

    #[test]
    fn app_config_default_serializes_and_deserializes() {
        // Arrange
        let config = AppConfig::default();

        // Act
        let toml_string = toml::to_string(&config).expect("serialize");
        let loaded: AppConfig = toml::from_str(&toml_string).expect("deserialize");

        // Assert
        assert_eq!(config, loaded);
    }

    #[test]
    fn session_config_serializes_to_toml_round_trip() {
        // Arrange
        let id = Uuid::new_v4();
        let session = SessionConfig {
            id,
            name: "prod-server".to_string(),
            host: "10.0.0.5".to_string(),
            port: 2222,
            user: "deploy".to_string(),
            auth_hint: "key".to_string(),
            tags: vec!["production".to_string()],
            folder: "infrastructure".to_string(),
        };

        // Act
        let toml_string = toml::to_string(&session).expect("serialize session");
        let loaded: SessionConfig = toml::from_str(&toml_string).expect("deserialize session");

        // Assert
        assert_eq!(session, loaded);
        assert_eq!(loaded.id, id);
        assert_eq!(loaded.port, 2222);
    }
}
