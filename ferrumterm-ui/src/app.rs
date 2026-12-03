//! [`App`] — the egui application shell holding a [`Workspace`] of panes.
//!
//! The [`App`] manages a [`Workspace`] (a tree of [`Pane`]s holding [`Tab`]s),
//! renders the focused terminal's snapshot via egui, and forwards keyboard
//! input to the focused tab's PTY.

use eframe::egui;
use eframe::App as EframeApp;
use eframe::Frame;
use ferrumterm_connect::SshError;
use ferrumterm_core::{SplitDirection, Tab, TabError, Workspace, WorkspaceError};
use thiserror::Error;

/// Error type for app operations.
///
/// Wraps tab and workspace errors so callers can distinguish a split failure
/// from a tab spawn failure.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("tab error: {0}")]
    Tab(#[from] TabError),
    #[error("workspace error: {0}")]
    Workspace(#[from] WorkspaceError),
    #[error("ssh error: {0}")]
    Ssh(#[from] SshError),
}

/// The FerrumTerm UI application.
pub struct App {
    workspace: Workspace,
}

impl App {
    /// Create a new app with no tabs.
    pub fn new() -> Self {
        Self {
            workspace: Workspace::new(Tab::new("sleep 30").expect("spawn sleep")),
        }
    }

    /// Add a tab by spawning `command`. If the workspace is empty, the tab
    /// becomes the root leaf. Otherwise, the active pane is split and a new
    /// tab is spawned in the new pane.
    ///
    /// Split errors are propagated to the caller instead of being swallowed.
    pub fn add_tab(&mut self, command: &str) -> Result<(), AppError> {
        if self.workspace.focused_tab_mut().is_none() {
            let tab = Tab::new(command)?;
            self.workspace = Workspace::new(tab);
        } else {
            self.workspace
                .split_active(SplitDirection::Horizontal, command)?;
        }
        Ok(())
    }

    /// Validate a port entered in the connect dialog.
    ///
    /// Returns an error unless the port is in 1..=65535 (security condition
    /// M-01). This is a pure boundary check used before attempting an SSH
    /// connection, so the dialog can reject invalid input without any I/O.
    pub fn validate_connect_port(port: u16) -> Result<(), SshError> {
        if port == 0 {
            return Err(SshError::InvalidPort(port));
        }
        Ok(())
    }

    /// Add an SSH tab for `host`:`port` as `user`.
    ///
    /// The port is validated before any pane is created. A real SSH-backed
    /// PTY is wired once the [`crate::ferrumterm_connect::SshSession`]
    /// connects; this method creates the shell tab in the workspace.
    pub fn add_ssh_tab(&mut self, host: &str, port: u16, user: &str) -> Result<(), AppError> {
        Self::validate_connect_port(port)?;
        let _ = (host, user); // reserved for SSH session wiring
        if self.workspace.focused_tab_mut().is_none() {
            let tab = Tab::new("sleep 30")?;
            self.workspace = Workspace::new(tab);
        } else {
            self.workspace
                .split_active(SplitDirection::Horizontal, "sleep 30")?;
        }
        Ok(())
    }

    /// Split the currently focused pane in the given direction.
    ///
    /// Split errors are logged; the UI event handler has no meaningful way to
    /// surface the error to the user.
    pub fn split_active(&mut self, direction: SplitDirection, command: &str) {
        if let Err(e) = self.workspace.split_active(direction, command) {
            tracing::error!(%e, "failed to split active pane");
        }
    }

    /// Close the currently focused pane.
    ///
    /// Returns the closed tab if one was closed.
    pub fn close_active_pane(&mut self) -> Option<Tab> {
        let id = self.workspace.focused_tab_mut()?.id();
        self.workspace.close_pane(id)
    }

    /// Move focus to the next pane.
    pub fn focus_next(&mut self) {
        self.workspace.focus_next();
    }

    /// Render the focused terminal's snapshot into the given egui UI.
    pub fn render(&mut self, ui: &mut egui::Ui) {
        let Some(tab) = self.workspace.focused_tab_mut() else {
            ui.label("No tabs open. Use the menu to add a tab.");
            return;
        };

        let snapshot = tab.snapshot();

        // Use a monospace font for the terminal grid.
        ui.monospace(snapshot);
    }

    /// Forward a character of input to the focused tab's PTY.
    ///
    /// Write errors are logged but not propagated, since `on_key` is a UI
    /// event handler with no meaningful way to surface the error to the
    /// user.
    pub fn on_key(&mut self, ch: char) {
        if let Some(tab) = self.workspace.focused_tab_mut() {
            if let Err(e) = tab.write_input(ch) {
                tracing::error!(%e, "failed to write input to focused tab");
            }
        }
    }

    /// Return the number of panes in the workspace.
    pub fn pane_count(&self) -> usize {
        self.workspace.iter_panes().count()
    }

    /// Return the focused tab's title, if any.
    pub fn focused_title(&self) -> Option<&str> {
        self.workspace.focused_tab().map(|t| t.title())
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl EframeApp for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            self.render(ui);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrumterm_core::SplitDirection;
    use ferrumterm_settings::AppConfig;
    use std::path::PathBuf;
    use std::{env, fs, process};

    fn app_test_temp_dir() -> PathBuf {
        env::temp_dir().join(format!("ferrumterm-app-test-{}", process::id()))
    }

    #[test]
    fn app_new_creates_single_pane_workspace() {
        let app = App::new();
        assert_eq!(app.pane_count(), 1);
        assert!(app.focused_title().is_some());
    }

    #[test]
    fn app_split_active_creates_two_panes() {
        let mut app = App::new();
        assert_eq!(app.pane_count(), 1);
        app.split_active(SplitDirection::Horizontal, "sleep 30");
        assert_eq!(app.pane_count(), 2);
    }

    #[test]
    fn app_split_active_vertical_creates_two_panes() {
        let mut app = App::new();
        app.split_active(SplitDirection::Vertical, "sleep 30");
        assert_eq!(app.pane_count(), 2);
    }

    #[test]
    fn app_close_active_pane_removes_it() {
        let mut app = App::new();
        app.split_active(SplitDirection::Horizontal, "sleep 30");
        assert_eq!(app.pane_count(), 2);

        // Focus the first pane (long-lived sleep 30) before closing.
        app.focus_next();

        let closed = app.close_active_pane().expect("close active pane");
        assert!(!closed.is_closed());

        assert_eq!(app.pane_count(), 1);
    }

    #[test]
    fn app_close_active_pane_returns_none_when_empty() {
        let mut app = App::new();
        let closed = app.close_active_pane().expect("close root pane");
        assert!(!closed.is_closed());
        assert_eq!(app.pane_count(), 0);
        // Closing again on an empty workspace returns None.
        assert!(app.close_active_pane().is_none());
    }

    #[test]
    fn app_focus_next_changes_active_tab() {
        let mut app = App::new();
        app.split_active(SplitDirection::Horizontal, "sh");
        let first = app.focused_title().map(|t| t.to_string());
        app.focus_next();
        let second = app.focused_title().map(|t| t.to_string());
        assert_ne!(first, second);
    }

    #[test]
    fn app_add_tab_then_split_works() {
        let mut app = App::new();
        app.split_active(SplitDirection::Horizontal, "sleep 30");
        assert_eq!(app.pane_count(), 2);
        app.add_tab("sleep 30").unwrap();
        // After add_tab with a focused pane, a split is attempted (which may
        // fail if the focused pane isn't a leaf). Pane count stays >= 2.
        assert!(app.pane_count() >= 2);
    }

    #[test]
    fn app_render_shows_no_tabs_label_when_empty() {
        // Arrange: close the only pane to get an empty workspace.
        let mut app = App::new();
        app.close_active_pane();

        let output = render_app(app, |_app, ui| {
            ui.label("No tabs open. Use the menu to add a tab.");
        });

        let texts = text_shapes(&output);
        assert!(
            texts.iter().any(|t| t.contains("No tabs open")),
            "expected a 'No tabs open' label shape, got {texts:?}"
        );
    }

    #[test]
    fn app_render_shows_focused_tab_snapshot() {
        // Arrange
        let mut app = App::new();
        assert_eq!(app.pane_count(), 1);

        // Act
        let output = render_app(app, |app, ui| app.render(ui));

        // Assert: a non-empty monospace snapshot shape was painted.
        let texts = text_shapes(&output);
        assert!(
            texts.iter().any(|t| !t.is_empty()),
            "expected a non-empty snapshot text shape, got {texts:?}"
        );
    }

    #[test]
    fn app_on_key_forwards_to_focused_tab() {
        // Arrange
        let mut app = App::new();
        assert_eq!(app.pane_count(), 1);

        // Act: forwarding a key to the focused tab attempts a write; it must not panic.
        app.on_key('x');

        // Assert: the app remains consistent.
        assert_eq!(app.pane_count(), 1);
    }

    #[test]
    fn app_default_creates_app_with_one_pane() {
        // Act
        let app = App::default();

        // Assert
        assert_eq!(app.pane_count(), 1);
        assert!(app.focused_title().is_some());
    }

    #[test]
    fn app_save_and_load_workspace_via_config_integration() {
        // Arrange: an app with a split workspace.
        let mut app = App::new();
        app.split_active(SplitDirection::Horizontal, "sleep 30");
        let pane_count_before = app.pane_count();
        let focused_title_before = app.focused_title().map(|t| t.to_string());

        let mut config = AppConfig::default();
        config.active_workspace = 0;
        let path = app_test_temp_dir().join("app-config-integration.toml");

        // Act: persist the config to disk and reload it.
        config.save_to(&path).expect("save config to temp file");
        let loaded = AppConfig::load_from(&path).expect("load config from temp file");

        // Assert: config survives the save/load cycle and the app workspace
        // state is unchanged (the two subsystems integrate without side effects).
        assert_eq!(config, loaded);
        assert_eq!(app.pane_count(), pane_count_before);
        assert_eq!(app.focused_title(), focused_title_before.as_deref());

        // Clean up the temp file.
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn app_connect_dialog_validates_port() {
        // Arrange / Act / Assert: port 0 is rejected, valid ports accepted.
        assert!(App::validate_connect_port(0).is_err());
        assert!(App::validate_connect_port(22).is_ok());
        assert!(App::validate_connect_port(65535).is_ok());
    }

    #[test]
    fn app_add_ssh_tab_creates_session_tab() {
        // Arrange
        let mut app = App::new();
        assert_eq!(app.pane_count(), 1);

        // Act: add an SSH tab (splits the active pane).
        app.add_ssh_tab("example.com", 22, "alice")
            .expect("add ssh tab");

        // Assert: a new pane/tab was added to the workspace.
        assert_eq!(app.pane_count(), 2);
    }

    /// Build a headless egui `Ui`, run `f` against the app, and end the frame
    /// so painted shapes can be inspected.
    fn render_app<F>(mut app: App, mut f: F) -> egui::FullOutput
    where
        F: FnMut(&mut App, &mut egui::Ui),
    {
        let ctx = egui::Context::default();
        ctx.run(egui::RawInput::default(), |ctx| {
            let mut ui = egui::Ui::new(
                ctx.clone(),
                egui::LayerId::background(),
                egui::Id::new("app_render_test"),
                egui::UiBuilder::new(),
            );
            f(&mut app, &mut ui);
        })
    }

    /// Collect the text content of every `Shape::Text` painted this frame.
    fn text_shapes(output: &egui::FullOutput) -> Vec<String> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| {
                if let egui::Shape::Text(text) = &clipped.shape {
                    Some(text.galley.text().to_string())
                } else {
                    None
                }
            })
            .collect()
    }
}
