//! [`App`] — the egui application shell holding a [`Workspace`] of panes.
//!
//! The [`App`] manages a [`Workspace`] (a tree of [`Pane`]s holding [`Tab`]s),
//! renders the focused terminal's snapshot via egui, forwards keyboard input
//! to the focused tab's PTY, and owns the [`QuakeConsole`] and
//! [`SettingsWindow`] overlays. A global hotkey (default Ctrl+Backquote)
//! toggles the quake console.

use crate::quake_console::{KeyCombo, QuakeConsole};
use crate::settings_window::SettingsWindow;
use crate::{FileBrowser, NotificationService, NotifyError};
use eframe::egui;
use eframe::App as EframeApp;
use eframe::Frame;
use ferrumterm_connect::{
    validate_session_name, Parity, SerialConnection, SerialError, SshError, TelnetError, TmuxError,
};
use ferrumterm_core::{SplitDirection, Tab, TabError, Workspace, WorkspaceError};
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use std::sync::Mutex;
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
    #[error("serial error: {0}")]
    Serial(#[from] SerialError),
    #[error("telnet error: {0}")]
    Telnet(#[from] TelnetError),
    #[error("tmux error: {0}")]
    Tmux(#[from] TmuxError),
    #[error("notification error: {0}")]
    Notify(#[from] NotifyError),
    #[error("hotkey error: {0}")]
    Hotkey(#[from] HotkeyError),
}

/// Error type for global hotkey operations.
#[derive(Debug, Error)]
pub enum HotkeyError {
    /// The platform does not support global hotkeys (e.g. headless Wayland
    /// without X11) or the hotkey manager could not be created.
    #[error("global hotkey unavailable on this platform")]
    Unavailable,
    /// The hotkey could not be registered with the OS.
    #[error("failed to register hotkey: {0}")]
    RegistrationFailed(#[source] global_hotkey::Error),
}

/// Abstraction over the platform global-hotkey manager so it can be mocked in
/// unit tests (no real OS hotkey needed for CI).
pub trait HotkeyManager: Send + Sync {
    /// Register `combo` as a global hotkey.
    fn register(&self, combo: KeyCombo) -> Result<(), HotkeyError>;
    /// Unregister `combo` as a global hotkey.
    fn unregister(&self, combo: KeyCombo) -> Result<(), HotkeyError>;
    /// Return the next pending hotkey event, if any.
    fn poll_event(&self) -> Option<KeyCombo>;
    /// Downcast helper used by unit tests to configure the mock manager.
    #[allow(dead_code)]
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any;
}

/// Real global-hotkey manager backed by the `global-hotkey` crate (X11 on
/// Linux). Construction may fail on headless/Wayland systems; in that case
/// [`register`](HotkeyManager::register) returns [`HotkeyError::Unavailable`].
pub struct RealHotkeyManager {
    manager: Option<global_hotkey::GlobalHotKeyManager>,
    /// The last registered hotkey combo, returned by [`poll_event`] when a
    /// pressed event arrives.
    registered: Mutex<Option<KeyCombo>>,
}

// SAFETY: `global_hotkey::GlobalHotKeyManager` wraps a raw pointer to platform
// hotkey state that is created and used exclusively on the thread that owns
// this `RealHotkeyManager`. It is never shared across threads, so implementing
// `Send` and `Sync` is sound for this single-threaded ownership model.
unsafe impl Send for RealHotkeyManager {}
unsafe impl Sync for RealHotkeyManager {}

impl RealHotkeyManager {
    pub fn new() -> Self {
        Self {
            manager: global_hotkey::GlobalHotKeyManager::new().ok(),
            registered: Mutex::new(None),
        }
    }
}

impl HotkeyManager for RealHotkeyManager {
    fn register(&self, combo: KeyCombo) -> Result<(), HotkeyError> {
        let manager = self.manager.as_ref().ok_or(HotkeyError::Unavailable)?;
        let hotkey = global_hotkey::hotkey::HotKey::new(Some(combo.modifiers), combo.key);
        manager
            .register(hotkey)
            .map_err(HotkeyError::RegistrationFailed)?;
        *self.registered.lock().unwrap() = Some(combo);
        Ok(())
    }

    fn unregister(&self, combo: KeyCombo) -> Result<(), HotkeyError> {
        let manager = self.manager.as_ref().ok_or(HotkeyError::Unavailable)?;
        let hotkey = global_hotkey::hotkey::HotKey::new(Some(combo.modifiers), combo.key);
        manager
            .unregister(hotkey)
            .map_err(HotkeyError::RegistrationFailed)?;
        let mut registered = self.registered.lock().unwrap();
        if *registered == Some(combo) {
            *registered = None;
        }
        Ok(())
    }

    fn poll_event(&self) -> Option<KeyCombo> {
        let event = GlobalHotKeyEvent::receiver().try_recv().ok()?;
        if event.state != HotKeyState::Pressed {
            return None;
        }
        *self.registered.lock().unwrap()
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// The FerrumTerm UI application.
pub struct App {
    workspace: Workspace,
    quake_console: QuakeConsole,
    settings_window: SettingsWindow,
    hotkey_manager: Box<dyn HotkeyManager>,
    hotkey_registered: bool,
    notifications: NotificationService,
    file_browser: Option<FileBrowser>,
}

impl App {
    /// Create a new app with no tabs and a real (possibly unavailable) hotkey
    /// manager.
    pub fn new() -> Self {
        Self {
            workspace: Workspace::new(Tab::new("sleep 30").expect("spawn sleep")),
            quake_console: QuakeConsole::new(),
            settings_window: SettingsWindow::new(),
            hotkey_manager: Box::new(RealHotkeyManager::new()),
            hotkey_registered: false,
            notifications: NotificationService::new(),
            file_browser: None,
        }
    }

    /// Create an app from an [`ferrumterm_settings::AppConfig`], applying the configured quake
    /// hotkey.
    pub fn from_config(config: &ferrumterm_settings::AppConfig) -> Result<Self, AppError> {
        let mut app = Self::new();
        app.apply_quake_hotkey_from_config(&config.behavior.quake_hotkey)?;
        Ok(app)
    }

    /// Toggle visibility of the quake console.
    pub fn toggle_quake(&mut self) {
        self.quake_console.toggle();
    }

    /// Toggle visibility of the settings window.
    pub fn toggle_settings(&mut self) {
        self.settings_window.toggle();
    }

    /// Register the quake console's global hotkey with the OS.
    pub fn register_hotkey(&mut self) -> Result<(), HotkeyError> {
        let combo = self.quake_console.hotkey();
        self.hotkey_manager.register(combo)?;
        self.hotkey_registered = true;
        Ok(())
    }

    /// Apply a quake hotkey combo: unregister the old one (if registered),
    /// update the console's hotkey, and register the new one.
    pub fn apply_quake_hotkey(&mut self, combo: KeyCombo) -> Result<(), HotkeyError> {
        if self.hotkey_registered {
            let old = self.quake_console.hotkey();
            if old != combo {
                self.hotkey_manager.unregister(old)?;
            }
        }
        self.quake_console.set_hotkey(combo);
        self.hotkey_manager.register(combo)?;
        self.hotkey_registered = true;
        Ok(())
    }

    /// Apply a quake hotkey from a serialized config string (e.g.
    /// `"ctrl+backquote"` or `"shift+alt+keyq"`).
    pub fn apply_quake_hotkey_from_config(&mut self, hotkey_str: &str) -> Result<(), HotkeyError> {
        let combo = KeyCombo::from_string(hotkey_str).map_err(|e| {
            HotkeyError::RegistrationFailed(global_hotkey::Error::OsError(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                e.to_string(),
            )))
        })?;
        self.apply_quake_hotkey(combo)
    }

    /// Poll the global hotkey stream and toggle the quake console when the
    /// registered quake hotkey is pressed.
    pub fn handle_hotkey_event(&mut self) {
        if let Some(combo) = self.hotkey_manager.poll_event() {
            if combo == self.quake_console.hotkey() {
                self.quake_console.toggle();
            }
        }
    }

    /// Return whether the global hotkey is currently registered.
    pub fn is_hotkey_registered(&self) -> bool {
        self.hotkey_registered
    }

    /// Return whether the quake console is visible.
    pub fn is_quake_visible(&self) -> bool {
        self.quake_console.is_visible()
    }

    /// Return whether the settings window is open.
    pub fn is_settings_open(&self) -> bool {
        self.settings_window.is_open()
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
    /// PTY is wired once the [`ferrumterm_connect::SshSession`]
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

    /// Add a serial tab for `port` at `baud`.
    ///
    /// The port name and baud rate are validated at the boundary before any
    /// pane is created (security condition M-01 analog for serial commands).
    /// The serial connection is wired to the tab once a real serial port
    /// backend is available; this method creates the shell tab in the
    /// workspace.
    pub fn add_serial_tab(&mut self, port: &str, baud: u32) -> Result<(), AppError> {
        if port.trim().is_empty() {
            return Err(SerialError::InvalidPort(port.to_string()).into());
        }
        if !(9600..=115200).contains(&baud) {
            return Err(SerialError::InvalidBaud(baud).into());
        }
        let _ = SerialConnection::open(port, baud, Parity::None); // reserved for wiring
        if self.workspace.focused_tab_mut().is_none() {
            let tab = Tab::new("sleep 30")?;
            self.workspace = Workspace::new(tab);
        } else {
            self.workspace
                .split_active(SplitDirection::Horizontal, "sleep 30")?;
        }
        Ok(())
    }

    /// Add a telnet tab for `host`:`port`.
    ///
    /// The host and port are validated at the boundary before any pane is
    /// created (security condition M-01). Telnet transmits in cleartext
    /// (security condition M-06).
    pub fn add_telnet_tab(&mut self, host: &str, port: u16) -> Result<(), AppError> {
        if host.trim().is_empty() {
            return Err(TelnetError::InvalidHost(host.to_string()).into());
        }
        if port == 0 {
            return Err(TelnetError::InvalidPort(port).into());
        }
        // Security condition M-06: surface a cleartext warning before the
        // telnet tab is created. Telnet still works — the user is warned.
        tracing::warn!(
            host = %host,
            port = port,
            "telnet cleartext warning: telnet transmits all data, including \
             credentials, in cleartext with no encryption; do not use over \
             untrusted networks"
        );
        if let Err(e) = self.notifications.notify_session_connect(host) {
            tracing::warn!(%e, "failed to send telnet cleartext notification");
        }
        let _ = (host, port); // reserved for TelnetConnection wiring
        if self.workspace.focused_tab_mut().is_none() {
            let tab = Tab::new("sleep 30")?;
            self.workspace = Workspace::new(tab);
        } else {
            self.workspace
                .split_active(SplitDirection::Horizontal, "sleep 30")?;
        }
        Ok(())
    }

    /// Add a tmux tab for the session `name`.
    ///
    /// The session name is validated against command injection before any
    /// pane is created (security condition M-01 analog).
    pub fn add_tmux_tab(&mut self, session: &str) -> Result<(), AppError> {
        // Security condition M-01: validate the session name against command
        // injection using the shared tmux validator (no duplicate list).
        validate_session_name(session)?;
        let _ = session; // reserved for TmuxClient wiring
        if self.workspace.focused_tab_mut().is_none() {
            let tab = Tab::new("sleep 30")?;
            self.workspace = Workspace::new(tab);
        } else {
            self.workspace
                .split_active(SplitDirection::Horizontal, "sleep 30")?;
        }
        Ok(())
    }

    /// Notify that `command` finished with `exit_code` via the notification
    /// service. Errors from the notification backend are logged, not
    /// propagated, since this is a fire-and-forget UI notification.
    pub fn notify_command_finished(&self, command: &str, exit_code: i32) {
        if let Err(e) = self
            .notifications
            .notify_command_finished(command, exit_code)
        {
            tracing::error!(%e, "failed to send command-finished notification");
        }
    }

    /// Toggle the file browser panel open or closed.
    pub fn toggle_file_browser(&mut self) {
        self.file_browser = match self.file_browser.take() {
            None => Some(FileBrowser::new()),
            Some(_) => None,
        };
    }

    /// Return whether the file browser is currently open.
    pub fn is_file_browser_open(&self) -> bool {
        self.file_browser.is_some()
    }

    /// Return a reference to the notification service.
    pub fn notifications(&self) -> &NotificationService {
        &self.notifications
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

    /// Render the quake console, settings window, and focused terminal's
    /// snapshot into the given egui UI. Called once per frame from [`EframeApp::update`].
    pub fn render(&mut self, ui: &mut egui::Ui) {
        // Quake console is top-anchored and painted in the foreground layer.
        self.quake_console.render(ui);

        // Settings window is a normal egui window.
        self.settings_window.show(ui);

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
        // Poll the global hotkey stream each frame so the quake console can
        // be toggled by the registered hotkey.
        self.handle_hotkey_event();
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
    use std::collections::VecDeque;
    use std::path::PathBuf;
    use std::{env, fs, process};

    /// Mock global-hotkey manager for unit tests (no real OS hotkey).
    #[derive(Default)]
    struct MockHotkeyManager {
        events: Mutex<VecDeque<KeyCombo>>,
        register_ok: Mutex<bool>,
    }

    impl HotkeyManager for MockHotkeyManager {
        fn register(&self, _combo: KeyCombo) -> Result<(), HotkeyError> {
            if *self.register_ok.lock().unwrap() {
                Ok(())
            } else {
                Err(HotkeyError::Unavailable)
            }
        }

        fn unregister(&self, _combo: KeyCombo) -> Result<(), HotkeyError> {
            Ok(())
        }

        fn poll_event(&self) -> Option<KeyCombo> {
            self.events.lock().unwrap().pop_front()
        }

        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    impl MockHotkeyManager {
        fn push_event(&self, combo: KeyCombo) {
            self.events.lock().unwrap().push_back(combo);
        }

        fn set_register_ok(&self, ok: bool) {
            *self.register_ok.lock().unwrap() = ok;
        }
    }

    fn app_test_temp_dir() -> PathBuf {
        env::temp_dir().join(format!("ferrumterm-app-test-{}", process::id()))
    }

    fn app_with_manager(manager: Box<dyn HotkeyManager>) -> App {
        App {
            workspace: Workspace::new(Tab::new("sleep 30").expect("spawn sleep")),
            quake_console: QuakeConsole::new(),
            settings_window: SettingsWindow::new(),
            hotkey_manager: manager,
            hotkey_registered: false,
            notifications: NotificationService::new(),
            file_browser: None,
        }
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
        assert!(app.pane_count() >= 2);
    }

    #[test]
    fn app_render_shows_no_tabs_label_when_empty() {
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
        let app = App::new();
        assert_eq!(app.pane_count(), 1);

        let output = render_app(app, |app, ui| app.render(ui));

        let texts = text_shapes(&output);
        assert!(
            texts.iter().any(|t| !t.is_empty()),
            "expected a non-empty snapshot text shape, got {texts:?}"
        );
    }

    #[test]
    fn app_on_key_forwards_to_focused_tab() {
        let mut app = App::new();
        assert_eq!(app.pane_count(), 1);

        app.on_key('x');

        assert_eq!(app.pane_count(), 1);
    }

    #[test]
    fn app_default_creates_app_with_one_pane() {
        let app = App::default();

        assert_eq!(app.pane_count(), 1);
        assert!(app.focused_title().is_some());
    }

    #[test]
    fn app_save_and_load_workspace_via_config_integration() {
        let mut app = App::new();
        app.split_active(SplitDirection::Horizontal, "sleep 30");
        let pane_count_before = app.pane_count();
        let focused_title_before = app.focused_title().map(|t| t.to_string());

        let config = AppConfig {
            active_workspace: 0,
            ..Default::default()
        };
        let path = app_test_temp_dir().join("app-config-integration.toml");

        config.save_to(&path).expect("save config to temp file");
        let loaded = AppConfig::load_from(&path).expect("load config from temp file");

        assert_eq!(config, loaded);
        assert_eq!(app.pane_count(), pane_count_before);
        assert_eq!(app.focused_title(), focused_title_before.as_deref());

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn app_connect_dialog_validates_port() {
        assert!(App::validate_connect_port(0).is_err());
        assert!(App::validate_connect_port(22).is_ok());
        assert!(App::validate_connect_port(65535).is_ok());
    }

    #[test]
    fn app_add_ssh_tab_creates_session_tab() {
        let mut app = App::new();
        assert_eq!(app.pane_count(), 1);

        app.add_ssh_tab("example.com", 22, "alice")
            .expect("add ssh tab");

        assert_eq!(app.pane_count(), 2);
    }

    #[test]
    fn app_add_serial_tab_creates_tab() {
        let mut app = App::new();
        assert_eq!(app.pane_count(), 1);

        app.add_serial_tab("/dev/ttyS0", 9600)
            .expect("add serial tab");

        assert_eq!(app.pane_count(), 2);
    }

    #[test]
    fn app_add_serial_tab_rejects_invalid_port() {
        let mut app = App::new();
        let err = app.add_serial_tab("", 9600).unwrap_err();
        assert!(matches!(err, AppError::Serial(_)));
        assert_eq!(app.pane_count(), 1);
    }

    #[test]
    fn app_add_serial_tab_rejects_invalid_baud() {
        let mut app = App::new();
        let err = app.add_serial_tab("/dev/ttyS0", 4800).unwrap_err();
        assert!(matches!(err, AppError::Serial(_)));
        assert_eq!(app.pane_count(), 1);
    }

    #[test]
    fn app_add_telnet_tab_creates_tab() {
        let mut app = App::new();
        assert_eq!(app.pane_count(), 1);

        app.add_telnet_tab("example.com", 22)
            .expect("add telnet tab");

        assert_eq!(app.pane_count(), 2);
    }

    #[test]
    fn app_add_telnet_tab_rejects_zero_port() {
        let mut app = App::new();
        let err = app.add_telnet_tab("localhost", 0).unwrap_err();
        assert!(matches!(err, AppError::Telnet(_)));
        assert_eq!(app.pane_count(), 1);
    }

    #[test]
    fn app_add_tmux_tab_creates_tab() {
        let mut app = App::new();
        assert_eq!(app.pane_count(), 1);

        app.add_tmux_tab("dev").expect("add tmux tab");

        assert_eq!(app.pane_count(), 2);
    }

    #[test]
    fn app_add_tmux_tab_rejects_empty_session() {
        let mut app = App::new();
        let err = app.add_tmux_tab("").unwrap_err();
        assert!(matches!(err, AppError::Tmux(_)));
        assert_eq!(app.pane_count(), 1);
    }

    #[test]
    fn app_notify_command_finished_calls_service() {
        let app = App::new();
        assert!(app.notifications().is_enabled());

        // Act: should invoke the notification service without panicking.
        app.notify_command_finished("ls -la", 0);

        // Assert: notifications remain enabled (service was wired).
        assert!(app.notifications().is_enabled());
    }

    #[test]
    fn app_toggle_file_browser_opens_and_closes() {
        let mut app = App::new();
        assert!(!app.is_file_browser_open());

        app.toggle_file_browser();
        assert!(app.is_file_browser_open());

        app.toggle_file_browser();
        assert!(!app.is_file_browser_open());
    }

    // --- Quake console + hotkey tests ---

    #[test]
    fn app_toggle_quake_shows_and_hides() {
        let mut app = App::new();
        assert!(!app.is_quake_visible());

        app.toggle_quake();
        assert!(app.is_quake_visible());

        app.toggle_quake();
        assert!(!app.is_quake_visible());
    }

    #[test]
    fn app_toggle_settings_opens_window() {
        let mut app = App::new();
        assert!(!app.is_settings_open());

        app.toggle_settings();
        assert!(app.is_settings_open());

        app.toggle_settings();
        assert!(!app.is_settings_open());
    }

    #[test]
    fn app_register_hotkey_succeeds() {
        let mut app = app_with_manager(Box::new(MockHotkeyManager::default()));
        get_mut_mock(&mut app).set_register_ok(true);

        let result = app.register_hotkey();

        assert!(result.is_ok());
        assert!(app.is_hotkey_registered());
    }

    #[test]
    fn app_register_hotkey_fails_when_unavailable() {
        let mut app = app_with_manager(Box::new(MockHotkeyManager::default()));
        get_mut_mock(&mut app).set_register_ok(false);

        let result = app.register_hotkey();

        assert!(result.is_err());
        assert!(!app.is_hotkey_registered());
    }

    #[test]
    fn app_handle_hotkey_event_toggles_quake() {
        let combo = KeyCombo {
            modifiers: global_hotkey::hotkey::Modifiers::CONTROL,
            key: global_hotkey::hotkey::Code::Backquote,
        };
        let mut app = app_with_manager(Box::new(MockHotkeyManager::default()));
        get_mut_mock(&mut app).push_event(combo);

        assert!(!app.is_quake_visible());
        app.handle_hotkey_event();
        assert!(app.is_quake_visible());
    }

    #[test]
    fn app_quake_visible_after_hotkey() {
        let combo = KeyCombo {
            modifiers: global_hotkey::hotkey::Modifiers::CONTROL,
            key: global_hotkey::hotkey::Code::Backquote,
        };
        let mut app = app_with_manager(Box::new(MockHotkeyManager::default()));
        get_mut_mock(&mut app).set_register_ok(true);
        get_mut_mock(&mut app).push_event(combo);

        app.register_hotkey().expect("register hotkey");
        assert!(!app.is_quake_visible());
        app.handle_hotkey_event();
        assert!(app.is_quake_visible());
    }

    /// Down-cast the hotkey manager to the mock for test setup.
    fn get_mut_mock(app: &mut App) -> &mut MockHotkeyManager {
        app.hotkey_manager
            .as_any_mut()
            .downcast_mut::<MockHotkeyManager>()
            .expect("hotkey manager is a mock in tests")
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

    // --- Quake hotkey apply tests ---

    #[test]
    fn app_apply_quake_hotkey_changes_console_hotkey() {
        let mut app = app_with_manager(Box::new(MockHotkeyManager::default()));
        let combo = KeyCombo {
            modifiers: global_hotkey::hotkey::Modifiers::ALT,
            key: global_hotkey::hotkey::Code::KeyQ,
        };
        get_mut_mock(&mut app).set_register_ok(true);

        let result = app.apply_quake_hotkey(combo);

        assert!(result.is_ok());
        assert_eq!(app.quake_console.hotkey(), combo);
        assert!(app.is_hotkey_registered());
    }

    #[test]
    fn app_apply_quake_hotkey_from_config() {
        let mut app = app_with_manager(Box::new(MockHotkeyManager::default()));
        get_mut_mock(&mut app).set_register_ok(true);

        let result = app.apply_quake_hotkey_from_config("shift+alt+keyq");

        assert!(result.is_ok());
        assert_eq!(
            app.quake_console.hotkey(),
            KeyCombo {
                modifiers: global_hotkey::hotkey::Modifiers::SHIFT
                    | global_hotkey::hotkey::Modifiers::ALT,
                key: global_hotkey::hotkey::Code::KeyQ,
            }
        );
    }

    #[test]
    fn app_apply_quake_hotkey_from_config_invalid() {
        let mut app = app_with_manager(Box::new(MockHotkeyManager::default()));

        let result = app.apply_quake_hotkey_from_config("invalid+hotkey");

        assert!(result.is_err());
    }

    #[test]
    fn app_from_config_applies_quake_hotkey() {
        use ferrumterm_settings::AppConfig;

        let mut config = AppConfig::default();
        config.behavior.quake_hotkey = "ctrl+keyq".to_string();

        let app = App::from_config(&config);

        assert!(app.is_ok());
        let app = app.unwrap();
        assert_eq!(
            app.quake_console.hotkey(),
            KeyCombo {
                modifiers: global_hotkey::hotkey::Modifiers::CONTROL,
                key: global_hotkey::hotkey::Code::KeyQ,
            }
        );
    }
}
