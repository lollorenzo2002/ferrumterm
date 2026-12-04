//! [`SettingsWindow`] — the settings / preferences window.
//!
//! Holds appearance (font size, colors, opacity) and behavior (startup shell,
//! quake hotkey, auto-reconnect) settings and can load from / save to an
//! [`AppConfig`](ferrumterm_settings::AppConfig) without mutating the source
//! config. The setting types are defined in [`ferrumterm_settings`] so they
//! can be serialized to TOML and shared between the UI and config layers.

use crate::quake_console::KeyCombo;
use eframe::egui;
use ferrumterm_settings::{AppConfig, AppearanceSettings, BehaviorSettings};
use thiserror::Error;

/// Error type for settings window operations.
#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("config error: {0}")]
    Config(#[from] ferrumterm_settings::ConfigError),
}

/// A lightweight summary of a saved connection for the connections list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionSummary {
    /// Connection name.
    pub name: String,
    /// Host address.
    pub host: String,
    /// Port.
    pub port: u16,
}

/// The settings / preferences window.
///
/// The window keeps an editable copy of the appearance and behavior settings.
/// [`SettingsWindow::load_from_config`] populates it from an [`AppConfig`] without mutating
/// the source; [`SettingsWindow::save_to_config`] produces a fresh [`AppConfig`] from the
/// editable copy.
pub struct SettingsWindow {
    /// Whether the window is open.
    open: bool,
    /// Appearance settings (editable copy).
    appearance: AppearanceSettings,
    /// Behavior settings (editable copy).
    behavior: BehaviorSettings,
    /// Saved connections shown in the connections list.
    connections: Vec<ConnectionSummary>,
}

impl SettingsWindow {
    /// Create a new closed settings window with default values.
    pub fn new() -> Self {
        Self {
            open: false,
            appearance: AppearanceSettings::default(),
            behavior: BehaviorSettings::default(),
            connections: Vec::new(),
        }
    }

    /// Toggle the open state of the window.
    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    /// Open the window.
    pub fn open(&mut self) {
        self.open = true;
    }

    /// Close the window.
    pub fn close(&mut self) {
        self.open = false;
    }

    /// Return whether the window is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Load settings from `config` into this window (does not mutate `config`).
    pub fn load_from_config(&mut self, config: &AppConfig) {
        self.appearance = config.appearance.clone();
        self.behavior = config.behavior.clone();
    }

    /// Save the window's editable settings into a fresh `AppConfig` (does not
    /// mutate any parameter).
    ///
    /// Validates appearance settings (font size 8.0..=72.0, opacity 0.0..=1.0)
    /// before producing the config. Returns SettingsError::Config with a
    /// [`ferrumterm_settings::ConfigError::Validation`] if any value is out of range (security
    /// condition D-15).
    pub fn save_to_config(&self) -> Result<AppConfig, SettingsError> {
        // Validate appearance settings before saving.
        AppearanceSettings::with_font_size(self.appearance.font_size())?;
        AppearanceSettings::with_opacity(self.appearance.opacity())?;

        Ok(AppConfig {
            appearance: self.appearance.clone(),
            behavior: self.behavior.clone(),
            ..Default::default()
        })
    }

    /// Return a reference to the appearance settings.
    pub fn appearance(&self) -> &AppearanceSettings {
        &self.appearance
    }

    /// Return a reference to the behavior settings.
    pub fn behavior(&self) -> &BehaviorSettings {
        &self.behavior
    }

    /// Set the quake hotkey combo used to toggle the console.
    pub fn set_quake_hotkey(&mut self, combo: KeyCombo) {
        self.behavior.quake_hotkey = combo.into_string();
    }

    /// Render the settings window UI.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        if !self.open {
            return;
        }
        egui::Window::new("Settings")
            .open(&mut self.open)
            .show(ui.ctx(), |ui| {
                ui.heading("Appearance");
                let mut font_size = self.appearance.font_size();
                if ui
                    .add(egui::DragValue::new(&mut font_size).prefix("Font size: "))
                    .changed()
                {
                    let _ = self.appearance.set_font_size(font_size);
                }
                ui.label(format!("Theme: {:?}", self.appearance.colors));
                let mut opacity = self.appearance.opacity();
                if ui
                    .add(egui::DragValue::new(&mut opacity).prefix("Opacity: "))
                    .changed()
                {
                    let _ = self.appearance.set_opacity(opacity);
                }

                ui.separator();
                ui.heading("Behavior");
                ui.label(format!("Startup shell: {}", self.behavior.startup_shell));
                ui.label(format!("Quake hotkey: {}", self.behavior.quake_hotkey));
                ui.checkbox(&mut self.behavior.auto_reconnect, "Auto-reconnect");

                ui.separator();
                ui.heading("Connections");
                if self.connections.is_empty() {
                    ui.label("No saved connections.");
                } else {
                    for conn in &self.connections {
                        ui.label(format!("{} ({}:{})", conn.name, conn.host, conn.port));
                    }
                }
            });
    }
}

impl Default for SettingsWindow {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrumterm_settings::AppConfig;

    #[test]
    fn settings_window_starts_closed() {
        // Arrange / Act
        let window = SettingsWindow::new();

        // Assert
        assert!(!window.is_open());
    }

    #[test]
    fn settings_window_toggle() {
        // Arrange
        let mut window = SettingsWindow::new();

        // Act: open
        window.toggle();

        // Assert
        assert!(window.is_open());

        // Act: close
        window.toggle();

        // Assert
        assert!(!window.is_open());
    }

    #[test]
    fn settings_appearance_defaults() {
        // Arrange / Act
        let appearance = AppearanceSettings::default();

        // Assert: sensible defaults
        assert!(appearance.font_size() > 0.0);
        assert!(appearance.opacity() >= 0.0 && appearance.opacity() <= 1.0);
    }

    #[test]
    fn settings_behavior_defaults() {
        // Arrange / Act
        let behavior = BehaviorSettings::default();

        // Assert
        assert!(!behavior.startup_shell.is_empty());
        assert!(behavior.auto_reconnect);
        assert!(!behavior.quake_hotkey.is_empty());
    }

    #[test]
    fn settings_load_save_round_trip() {
        // Arrange
        let mut window = SettingsWindow::new();
        let config = AppConfig::default();

        // Act: load from config
        window.load_from_config(&config);

        // Assert: window still closed, defaults applied (config not mutated)
        assert!(!window.is_open());
        assert!(window.appearance().font_size() > 0.0);
        assert_eq!(config, AppConfig::default());

        // Act: modify the editable copy, then save to a fresh config.
        window
            .appearance
            .set_font_size(16.0)
            .expect("valid font size");
        window.behavior.auto_reconnect = false;
        let saved = window.save_to_config().expect("save to config");

        // Assert: the saved config reflects the modifications.
        assert_eq!(saved.appearance.font_size(), 16.0);
        assert!(!saved.behavior.auto_reconnect);
        // The source config is unchanged.
        assert_eq!(config, AppConfig::default());
    }
}
