//! [`AppConfig`] — persistent application configuration serialized to TOML.
//!
//! The configuration holds a list of workspaces and the index of the active
//! workspace. Workspaces are serialized as a tree of pane configs (leaf tabs
//! with their id and title, plus horizontal/vertical split nodes).

use std::fs;
use std::path::PathBuf;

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

/// The top-level application configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    /// All saved workspaces.
    pub workspaces: Vec<WorkspaceConfig>,
    /// Index of the active workspace.
    pub active_workspace: usize,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            workspaces: vec![WorkspaceConfig::empty()],
            active_workspace: 0,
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
        if !path.exists() {
            return Ok(Self::default());
        }
        let contents = fs::read_to_string(&path).map_err(ConfigError::Io)?;
        let config: AppConfig = toml::from_str(&contents).map_err(ConfigError::TomlDe)?;
        Ok(config)
    }

    /// Save the configuration to disk.
    pub fn save(&self) -> Result<(), ConfigError> {
        let path = Self::config_path()?;
        let contents = toml::to_string(self).map_err(ConfigError::Toml)?;
        fs::write(&path, contents).map_err(ConfigError::Io)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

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
}
