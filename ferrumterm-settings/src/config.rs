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
    #[error("validation error: {0}")]
    Validation(String),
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

/// Serial parity setting for a saved serial connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SerialParity {
    /// No parity bit.
    None,
    /// Even parity.
    Even,
    /// Odd parity.
    Odd,
}

/// Serial newline mode for a saved serial connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SerialNewline {
    /// Carriage return only (`\r`).
    Cr,
    /// Line feed only (`\n`).
    Lf,
    /// Carriage return + line feed (`\r\n`).
    CrLf,
}

/// A serializable saved serial connection configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerialConnectionConfig {
    /// Serial port name (e.g. `/dev/ttyS0` or `COM1`).
    pub port: String,
    /// Baud rate (9600..=115200+).
    pub baud: u32,
    /// Parity setting.
    pub parity: SerialParity,
    /// Newline translation mode.
    pub newline: SerialNewline,
    /// Whether hex view is enabled.
    pub hex_view: bool,
}

/// A serializable saved telnet connection configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelnetConnectionConfig {
    /// Remote host.
    pub host: String,
    /// Telnet port (1..=65535).
    pub port: u16,
}

/// A serializable saved tmux session configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TmuxConnectionConfig {
    /// tmux session name.
    pub session: String,
}

/// A serializable color theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorTheme {
    /// Dark background, light text.
    Dark,
    /// Light background, dark text.
    Light,
    /// True black background, green/amber text.
    Retro,
}

/// Appearance settings: font size, color theme, opacity.
///
/// `f32` fields prevent deriving `Eq`, so this uses `PartialEq` only.
///
/// `font_size` and `opacity` are private with validated accessors to enforce
/// range invariants at the boundary (security condition D-15). serde can still
/// populate private fields during deserialization, so [`validate`] must be
/// called after [`toml::from_str`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppearanceSettings {
    /// UI font size in logical pixels.
    font_size: f32,
    /// Color theme.
    pub colors: ColorTheme,
    /// Window opacity (0.0 = fully transparent, 1.0 = opaque).
    opacity: f32,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            font_size: 14.0,
            colors: ColorTheme::Dark,
            opacity: 1.0,
        }
    }
}

/// Valid font size range in logical pixels (8.0..=72.0).
pub const FONT_SIZE_MIN: f32 = 8.0;
pub const FONT_SIZE_MAX: f32 = 72.0;

/// Valid opacity range (0.0..=1.0).
pub const OPACITY_MIN: f32 = 0.0;
pub const OPACITY_MAX: f32 = 1.0;

impl AppearanceSettings {
    /// Create a new `AppearanceSettings` with `font_size`, validating that it
    /// is within 8.0..=72.0 (security condition D-15).
    pub fn with_font_size(font_size: f32) -> Result<Self, ConfigError> {
        if !(FONT_SIZE_MIN..=FONT_SIZE_MAX).contains(&font_size) {
            return Err(ConfigError::Validation(format!(
                "font size {font_size} is outside valid range {FONT_SIZE_MIN}..={FONT_SIZE_MAX}"
            )));
        }
        Ok(Self {
            font_size,
            ..Default::default()
        })
    }

    /// Create a new `AppearanceSettings` with `opacity`, validating that it
    /// is within 0.0..=1.0 (security condition D-15).
    pub fn with_opacity(opacity: f32) -> Result<Self, ConfigError> {
        if !(OPACITY_MIN..=OPACITY_MAX).contains(&opacity) {
            return Err(ConfigError::Validation(format!(
                "opacity {opacity} is outside valid range {OPACITY_MIN}..={OPACITY_MAX}"
            )));
        }
        Ok(Self {
            opacity,
            ..Default::default()
        })
    }

    /// Set the font size, validating the range. Returns `ConfigError::Validation`
    /// if out of bounds.
    pub fn set_font_size(&mut self, font_size: f32) -> Result<(), ConfigError> {
        if !(FONT_SIZE_MIN..=FONT_SIZE_MAX).contains(&font_size) {
            return Err(ConfigError::Validation(format!(
                "font size {font_size} is outside valid range {FONT_SIZE_MIN}..={FONT_SIZE_MAX}"
            )));
        }
        self.font_size = font_size;
        Ok(())
    }

    /// Set the opacity, validating the range. Returns `ConfigError::Validation`
    /// if out of bounds.
    pub fn set_opacity(&mut self, opacity: f32) -> Result<(), ConfigError> {
        if !(OPACITY_MIN..=OPACITY_MAX).contains(&opacity) {
            return Err(ConfigError::Validation(format!(
                "opacity {opacity} is outside valid range {OPACITY_MIN}..={OPACITY_MAX}"
            )));
        }
        self.opacity = opacity;
        Ok(())
    }

    /// Return the font size in logical pixels.
    pub fn font_size(&self) -> f32 {
        self.font_size
    }

    /// Return the window opacity (0.0 = fully transparent, 1.0 = opaque).
    pub fn opacity(&self) -> f32 {
        self.opacity
    }

    /// Validate both `font_size` and `opacity` are within their valid ranges.
    ///
    /// Called after TOML deserialization because serde can populate private
    /// fields directly, bypassing the validated constructors and setters.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !(FONT_SIZE_MIN..=FONT_SIZE_MAX).contains(&self.font_size) {
            return Err(ConfigError::Validation(format!(
                "font size {} is outside valid range {FONT_SIZE_MIN}..={FONT_SIZE_MAX}",
                self.font_size
            )));
        }
        if !(OPACITY_MIN..=OPACITY_MAX).contains(&self.opacity) {
            return Err(ConfigError::Validation(format!(
                "opacity {} is outside valid range {OPACITY_MIN}..={OPACITY_MAX}",
                self.opacity
            )));
        }
        Ok(())
    }
}

/// Behavior settings: startup shell, quake hotkey, auto-reconnect.
///
/// The quake hotkey is stored as a serialized string (e.g. `"ctrl+backquote"`)
/// so it survives TOML serialization without pulling the platform hotkey crate
/// into the settings layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BehaviorSettings {
    /// Shell command launched on startup.
    pub startup_shell: String,
    /// Serialized global hotkey for toggling the quake console.
    pub quake_hotkey: String,
    /// Whether to auto-reconnect dropped sessions.
    pub auto_reconnect: bool,
}

impl Default for BehaviorSettings {
    fn default() -> Self {
        Self {
            startup_shell: "sh".to_string(),
            quake_hotkey: "ctrl+backquote".to_string(),
            auto_reconnect: true,
        }
    }
}

/// The top-level application configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    /// All saved workspaces.
    pub workspaces: Vec<WorkspaceConfig>,
    /// Index of the active workspace.
    pub active_workspace: usize,
    /// All saved SSH sessions.
    pub sessions: Vec<SessionConfig>,
    /// All saved serial connections.
    pub serial_connections: Vec<SerialConnectionConfig>,
    /// All saved telnet connections.
    pub telnet_connections: Vec<TelnetConnectionConfig>,
    /// All saved tmux sessions.
    pub tmux_connections: Vec<TmuxConnectionConfig>,
    /// Appearance settings (font size, colors, opacity).
    pub appearance: AppearanceSettings,
    /// Behavior settings (startup shell, quake hotkey, auto-reconnect).
    pub behavior: BehaviorSettings,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            workspaces: vec![WorkspaceConfig::empty()],
            active_workspace: 0,
            sessions: Vec::new(),
            serial_connections: Vec::new(),
            telnet_connections: Vec::new(),
            tmux_connections: Vec::new(),
            appearance: AppearanceSettings::default(),
            behavior: BehaviorSettings::default(),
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
        // Validate appearance settings after deserialization: serde can
        // populate private fields directly, bypassing validated constructors.
        config.appearance.validate()?;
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
            ..Default::default()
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

    #[test]
    fn app_config_appearance_round_trip() {
        // Arrange
        let appearance = AppearanceSettings {
            font_size: 16.0,
            colors: ColorTheme::Retro,
            opacity: 0.85,
        };

        // Act
        let toml_string = toml::to_string(&appearance).expect("serialize appearance");
        let loaded: AppearanceSettings =
            toml::from_str(&toml_string).expect("deserialize appearance");

        // Assert
        assert_eq!(appearance, loaded);
        assert_eq!(loaded.font_size(), 16.0);
        assert!(matches!(loaded.colors, ColorTheme::Retro));
        assert_eq!(loaded.opacity(), 0.85);
    }

    #[test]
    fn app_config_behavior_round_trip() {
        // Arrange
        let behavior = BehaviorSettings {
            startup_shell: "zsh".to_string(),
            quake_hotkey: "ctrl+backquote".to_string(),
            auto_reconnect: false,
        };

        // Act
        let toml_string = toml::to_string(&behavior).expect("serialize behavior");
        let loaded: BehaviorSettings = toml::from_str(&toml_string).expect("deserialize behavior");

        // Assert
        assert_eq!(behavior, loaded);
        assert_eq!(loaded.startup_shell, "zsh");
        assert_eq!(loaded.quake_hotkey, "ctrl+backquote");
        assert!(!loaded.auto_reconnect);
    }

    #[test]
    fn app_config_appearance_behavior_round_trip_with_config() {
        // Arrange
        let mut config = AppConfig::default();
        config
            .appearance
            .set_font_size(18.0)
            .expect("valid font size");
        config.appearance.colors = ColorTheme::Light;
        config.behavior.startup_shell = "bash".to_string();
        config.behavior.auto_reconnect = false;

        // Act
        let toml_string = toml::to_string(&config).expect("serialize config");
        let loaded: AppConfig = toml::from_str(&toml_string).expect("deserialize config");

        // Assert
        assert_eq!(config, loaded);
        assert_eq!(loaded.appearance.font_size(), 18.0);
        assert!(matches!(loaded.appearance.colors, ColorTheme::Light));
        assert_eq!(loaded.behavior.startup_shell, "bash");
        assert!(!loaded.behavior.auto_reconnect);
    }

    #[test]
    fn serial_connection_config_serializes() {
        // Arrange
        let config = SerialConnectionConfig {
            port: "/dev/ttyUSB0".to_string(),
            baud: 115200,
            parity: SerialParity::Even,
            newline: SerialNewline::CrLf,
            hex_view: true,
        };

        // Act
        let toml_string = toml::to_string(&config).expect("serialize serial config");
        let loaded: SerialConnectionConfig =
            toml::from_str(&toml_string).expect("deserialize serial config");

        // Assert
        assert_eq!(config, loaded);
        assert_eq!(loaded.port, "/dev/ttyUSB0");
        assert_eq!(loaded.baud, 115200);
        assert!(matches!(loaded.parity, SerialParity::Even));
        assert!(matches!(loaded.newline, SerialNewline::CrLf));
        assert!(loaded.hex_view);
    }

    #[test]
    fn telnet_connection_config_serializes() {
        // Arrange
        let config = TelnetConnectionConfig {
            host: "example.com".to_string(),
            port: 2222,
        };

        // Act
        let toml_string = toml::to_string(&config).expect("serialize telnet config");
        let loaded: TelnetConnectionConfig =
            toml::from_str(&toml_string).expect("deserialize telnet config");

        // Assert
        assert_eq!(config, loaded);
        assert_eq!(loaded.host, "example.com");
        assert_eq!(loaded.port, 2222);
    }

    #[test]
    fn app_config_serial_telnet_tmux_round_trip() {
        // Arrange
        let mut config = AppConfig::default();
        config.serial_connections.push(SerialConnectionConfig {
            port: "/dev/ttyS0".to_string(),
            baud: 9600,
            parity: SerialParity::None,
            newline: SerialNewline::Lf,
            hex_view: false,
        });
        config.telnet_connections.push(TelnetConnectionConfig {
            host: "localhost".to_string(),
            port: 23,
        });
        config.tmux_connections.push(TmuxConnectionConfig {
            session: "dev".to_string(),
        });

        // Act
        let toml_string = toml::to_string(&config).expect("serialize config");
        let loaded: AppConfig = toml::from_str(&toml_string).expect("deserialize config");

        // Assert
        assert_eq!(config, loaded);
        assert_eq!(loaded.serial_connections.len(), 1);
        assert_eq!(loaded.telnet_connections.len(), 1);
        assert_eq!(loaded.tmux_connections.len(), 1);
        assert_eq!(loaded.serial_connections[0].port, "/dev/ttyS0");
        assert_eq!(loaded.telnet_connections[0].host, "localhost");
        assert_eq!(loaded.tmux_connections[0].session, "dev");
    }

    #[test]
    fn appearance_with_font_size_valid() {
        // Act
        let appearance = AppearanceSettings::with_font_size(16.0).expect("valid font size");

        // Assert
        assert_eq!(appearance.font_size(), 16.0);
    }

    #[test]
    fn appearance_with_font_size_below_min() {
        // Act
        let err = AppearanceSettings::with_font_size(7.0).unwrap_err();

        // Assert
        assert!(matches!(err, ConfigError::Validation(_)));
    }

    #[test]
    fn appearance_with_font_size_above_max() {
        // Act
        let err = AppearanceSettings::with_font_size(100.0).unwrap_err();

        // Assert
        assert!(matches!(err, ConfigError::Validation(_)));
    }

    #[test]
    fn appearance_with_font_size_boundary_values() {
        // Act / Assert: boundary values are accepted.
        AppearanceSettings::with_font_size(8.0).expect("min font size");
        AppearanceSettings::with_font_size(72.0).expect("max font size");
    }

    #[test]
    fn appearance_with_opacity_valid() {
        // Act
        let appearance = AppearanceSettings::with_opacity(0.5).expect("valid opacity");

        // Assert
        assert_eq!(appearance.opacity(), 0.5);
    }

    #[test]
    fn appearance_with_opacity_below_min() {
        // Act
        let err = AppearanceSettings::with_opacity(-0.1).unwrap_err();

        // Assert
        assert!(matches!(err, ConfigError::Validation(_)));
    }

    #[test]
    fn appearance_with_opacity_above_max() {
        // Act
        let err = AppearanceSettings::with_opacity(1.5).unwrap_err();

        // Assert
        assert!(matches!(err, ConfigError::Validation(_)));
    }

    #[test]
    fn appearance_with_opacity_boundary_values() {
        // Act / Assert: boundary values are accepted.
        AppearanceSettings::with_opacity(0.0).expect("min opacity");
        AppearanceSettings::with_opacity(1.0).expect("max opacity");
    }

    #[test]
    fn appearance_set_font_size_valid() {
        // Arrange
        let mut appearance = AppearanceSettings::default();

        // Act
        let result = appearance.set_font_size(18.0);

        // Assert
        assert!(result.is_ok());
        assert_eq!(appearance.font_size(), 18.0);
    }

    #[test]
    fn appearance_set_font_size_invalid() {
        // Arrange
        let mut appearance = AppearanceSettings::default();

        // Act
        let result = appearance.set_font_size(200.0);

        // Assert
        assert!(result.is_err());
        assert_eq!(appearance.font_size(), 14.0); // unchanged
    }

    #[test]
    fn appearance_set_opacity_valid() {
        // Arrange
        let mut appearance = AppearanceSettings::default();

        // Act
        let result = appearance.set_opacity(0.75);

        // Assert
        assert!(result.is_ok());
        assert_eq!(appearance.opacity(), 0.75);
    }

    #[test]
    fn appearance_set_opacity_invalid() {
        // Arrange
        let mut appearance = AppearanceSettings::default();

        // Act
        let result = appearance.set_opacity(2.0);

        // Assert
        assert!(result.is_err());
        assert_eq!(appearance.opacity(), 1.0); // unchanged
    }

    // --- load_from() validation tests (out-of-range values rejected via TOML) ---

    #[test]
    fn app_config_load_from_rejects_out_of_range_font_size() {
        // Arrange: serialize a default config with an out-of-range font_size
        // (direct field access OK in test module; bypasses validated setter).
        let dir = test_temp_dir();
        fs::create_dir_all(&dir).expect("create test dir");
        let path = dir.join("font-size-oom.toml");
        let mut config = AppConfig::default();
        config.appearance.font_size = 100.0; // out of range: > 72.0
        let toml_content = toml::to_string(&config).expect("serialize config");
        fs::write(&path, toml_content).expect("write toml file");

        // Act
        let result = AppConfig::load_from(&path);

        // Assert: out-of-range font size is rejected after deserialization.
        let _ = fs::remove_file(&path);
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), ConfigError::Validation(_)));
    }

    #[test]
    fn app_config_load_from_rejects_out_of_range_opacity() {
        // Arrange: serialize a default config with an out-of-range opacity.
        let dir = test_temp_dir();
        fs::create_dir_all(&dir).expect("create test dir");
        let path = dir.join("opacity-oom.toml");
        let mut config = AppConfig::default();
        config.appearance.opacity = 1.5; // out of range: > 1.0
        let toml_content = toml::to_string(&config).expect("serialize config");
        fs::write(&path, toml_content).expect("write toml file");

        // Act
        let result = AppConfig::load_from(&path);

        // Assert: out-of-range opacity is rejected after deserialization.
        let _ = fs::remove_file(&path);
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), ConfigError::Validation(_)));
    }

    #[test]
    fn app_config_load_from_accepts_valid_appearance_ranges() {
        // Arrange: serialize a default config with boundary-valid values.
        let dir = test_temp_dir();
        fs::create_dir_all(&dir).expect("create test dir");
        let path = dir.join("appearance-valid.toml");
        let mut config = AppConfig::default();
        config.appearance.font_size = 8.0; // min boundary
        config.appearance.opacity = 0.0; // min boundary
        let toml_content = toml::to_string(&config).expect("serialize config");
        fs::write(&path, toml_content).expect("write toml file");

        // Act
        let result = AppConfig::load_from(&path);

        // Assert: boundary values are accepted after deserialization.
        let _ = fs::remove_file(&path);
        assert!(result.is_ok());
        let config = result.expect("load should succeed");
        assert_eq!(config.appearance.font_size(), 8.0);
        assert_eq!(config.appearance.opacity(), 0.0);
    }
}
