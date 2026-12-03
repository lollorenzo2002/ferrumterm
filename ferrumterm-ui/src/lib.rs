//! FerrumTerm user interface.

mod app;
mod file_browser;
mod notifications;
mod quake_console;
mod settings_window;
mod split_pane;

pub use app::App;
pub use ferrumterm_settings::{AppearanceSettings, BehaviorSettings, ColorTheme};
pub use file_browser::FileBrowser;
pub use notifications::{NotificationService, NotifyError};
pub use quake_console::{KeyCombo, QuakeConsole};
pub use settings_window::{ConnectionSummary, SettingsWindow};
pub use split_pane::{SplitPane, TabBar};

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Placeholder {
        value: u32,
    }

    #[test]
    fn test_serde_derive_compiles() {
        let p = Placeholder { value: 42 };
        assert_eq!(p.value, 42);
    }
}
