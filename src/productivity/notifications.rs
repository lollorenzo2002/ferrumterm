//! Desktop notification on command finish (Step 5.4).
//!
//! Sends desktop notifications when a long-running command finishes.

#![allow(dead_code)]

use notify_rust::Notification;
use std::time::{Duration, Instant};

/// Configuration for command finish notifications.
#[derive(Debug, Clone, Default)]
pub struct NotificationConfig {
    /// Minimum duration (seconds) a command must run to trigger a notification.
    pub min_duration_secs: u64,
    /// Whether notifications are enabled.
    pub enabled: bool,
    /// Application name for notifications.
    pub app_name: String,
}

impl NotificationConfig {
    pub fn new() -> Self {
        Self {
            min_duration_secs: 30,
            enabled: true,
            app_name: "FerrumTerm".to_string(),
        }
    }
}

/// Manages desktop notifications for command completion.
#[derive(Debug, Clone, Default)]
pub struct NotificationManager {
    config: NotificationConfig,
    /// Tracks when commands started (command key -> start time).
    command_starts: std::collections::HashMap<String, Instant>,
}

impl NotificationManager {
    /// Create a new notification manager with default config.
    pub fn new() -> Self {
        Self {
            config: NotificationConfig::new(),
            command_starts: std::collections::HashMap::new(),
        }
    }

    /// Create with custom config.
    pub fn with_config(config: NotificationConfig) -> Self {
        Self {
            config,
            command_starts: std::collections::HashMap::new(),
        }
    }

    /// Record that a command has started.
    pub fn command_started(&mut self, command_key: String) {
        self.command_starts.insert(command_key, Instant::now());
    }

    /// Record that a command has finished and send a notification if appropriate.
    pub fn command_finished(&mut self, command_key: &str, command: &str, exit_code: Option<i32>) {
        if !self.config.enabled {
            self.command_starts.remove(command_key);
            return;
        }

        let duration = self
            .command_starts
            .remove(command_key)
            .map(|start| start.elapsed());

        let should_notify = duration.is_some_and(|d| d.as_secs() >= self.config.min_duration_secs);

        if should_notify {
            let status = match exit_code {
                Some(0) => "finished successfully",
                Some(code) => &format!("finished with exit code {}", code),
                None => "finished",
            };

            let duration_str = duration
                .map(|d| {
                    let secs = d.as_secs();
                    if secs >= 60 {
                        format!("{}m {}s", secs / 60, secs % 60)
                    } else {
                        format!("{}s", secs)
                    }
                })
                .unwrap_or_else(|| "unknown".to_string());

            let _ = Notification::new()
                .summary(&format!("{} — {}", self.config.app_name, command))
                .body(&format!("Command {} ({})", status, duration_str))
                .show();
        }
    }

    /// Set the minimum duration for triggering notifications.
    pub fn set_min_duration(&mut self, secs: u64) {
        self.config.min_duration_secs = secs;
    }

    /// Enable or disable notifications.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.config.enabled = enabled;
    }

    /// Return whether notifications are enabled.
    pub fn is_enabled(&self) -> bool {
        self.config.enabled
    }

    /// Return the current minimum duration.
    pub fn min_duration(&self) -> u64 {
        self.config.min_duration_secs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_notification_disabled() {
        let mut mgr = NotificationManager::new();
        mgr.set_enabled(false);
        mgr.command_started("cmd1".to_string());
        mgr.command_finished("cmd1", "sleep 10", Some(0));
        // Should not panic when notifications disabled
    }

    #[test]
    fn test_notification_short_command() {
        let mut mgr = NotificationManager::new();
        mgr.set_enabled(true);
        mgr.set_min_duration(300); // 5 minutes
        mgr.command_started("cmd1".to_string());
        // Command finished quickly, no notification
        mgr.command_finished("cmd1", "echo hi", Some(0));
        // Should not panic
    }

    #[test]
    fn test_config_defaults() {
        let config = NotificationConfig::new();
        assert_eq!(config.min_duration_secs, 30);
        assert!(config.enabled);
        assert_eq!(config.app_name, "FerrumTerm");
    }
}
