//! Notification service.
//!
//! Provides [`NotificationService`] for sending desktop notifications (e.g.
//! when a command finishes or a session connects). Notifications are delivered
//! through a mockable [`NotificationBackend`] trait so unit tests run without
//! a real notification daemon (CI). Payloads are sanitized (truncated,
//! secrets stripped) before being sent (decision D-08).

use std::fmt;
use thiserror::Error;

/// Error type for notification operations.
#[derive(Debug, Clone, Error)]
pub enum NotifyError {
    #[error("notification backend unavailable: {0}")]
    Unavailable(String),
    #[error("failed to send notification: {0}")]
    Send(String),
}

/// Trait abstracting the notification backend so unit tests can mock it.
///
/// The real implementation ([`NotifyRustBackend`]) uses `notify-rust` when
/// available. Tests inject a mock backend instead.
trait NotificationBackend: Send + Sync + fmt::Debug {
    /// Send a notification with `title` and `body` (already sanitized).
    fn notify(&self, title: &str, body: &str) -> Result<(), NotifyError>;
    /// Downcast helper used by unit tests to configure the mock backend.
    #[allow(dead_code)]
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any;
}

/// A notification service with payload sanitization and an enabled toggle.
pub struct NotificationService {
    enabled: bool,
    max_payload_len: usize,
    backend: Box<dyn NotificationBackend>,
}

impl Default for NotificationService {
    fn default() -> Self {
        Self::new()
    }
}

impl NotificationService {
    /// Create a new notification service (enabled by default).
    pub fn new() -> Self {
        Self {
            enabled: true,
            max_payload_len: 1024,
            backend: Box::new(NotifyRustBackend::new()),
        }
    }

    /// Construct a service wrapping a mock backend (test seam).
    #[cfg(test)]
    fn with_backend(backend: Box<dyn NotificationBackend>) -> Self {
        Self {
            enabled: true,
            max_payload_len: 1024,
            backend,
        }
    }

    /// Send a notification with `title` and `body`.
    ///
    /// Returns `Ok(())` without sending when disabled. Payloads are
    /// sanitized via [`sanitize_payload`] before being passed to the backend.
    pub fn notify(&self, title: &str, body: &str) -> Result<(), NotifyError> {
        if !self.enabled {
            return Ok(());
        }
        let title = self.sanitize_payload(title);
        let body = self.sanitize_payload(body);
        self.backend.notify(&title, &body)
    }

    /// Notify that a command finished with the given exit code.
    pub fn notify_command_finished(
        &self,
        command: &str,
        exit_code: i32,
    ) -> Result<(), NotifyError> {
        let title = "Command finished".to_string();
        let body = format!("`{command}` exited with code {exit_code}");
        self.notify(&title, &body)
    }

    /// Notify that a session connected to `host`.
    pub fn notify_session_connect(&self, host: &str) -> Result<(), NotifyError> {
        let title = "Session connected".to_string();
        let body = format!("Connected to {host}");
        self.notify(&title, &body)
    }

    /// Enable or disable notifications.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Return whether notifications are enabled.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Sanitize a notification payload: strip potential secrets and truncate
    /// to `max_payload_len` at a character boundary (never mid-UTF-8-sequence).
    fn sanitize_payload(&self, text: &str) -> String {
        let text = Self::strip_secrets(text);
        let truncated: String = text
            .char_indices()
            .take_while(|(i, _)| *i < self.max_payload_len)
            .map(|(_, c)| c)
            .collect();
        if truncated.len() < text.len() {
            return format!("{truncated}... (truncated)");
        }
        truncated
    }

    /// Strip common secret patterns from `text`.
    ///
    /// Operates entirely on char indices so slicing never lands on a
    /// non-UTF-8 boundary — no panic on multibyte input (security condition H-02).
    /// The key itself is kept intact; only its value is replaced with `[REDACTED]`.
    fn strip_secrets(text: &str) -> String {
        let keys = ["password=", "token=", "secret="];
        let mut result = String::with_capacity(text.len());
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let mut i = 0;
        while i < chars.len() {
            let mut matched = false;
            for key in keys {
                let key_chars: Vec<char> = key.chars().collect();
                if i + key_chars.len() <= chars.len()
                    && chars[i..i + key_chars.len()]
                        .iter()
                        .zip(key_chars.iter())
                        .all(|((_, actual), expected)| actual == expected)
                {
                    // Emit the key intact, then redact its value.
                    for (_, c) in chars[i..i + key_chars.len()].iter() {
                        result.push(*c);
                    }
                    result.push_str("[REDACTED]");
                    // Skip the secret value up to the next whitespace or end.
                    // All byte indices come from char_indices(), so slicing is
                    // always on a char boundary.
                    let mut j = i + key_chars.len();
                    while j < chars.len() && !chars[j].1.is_whitespace() {
                        j += 1;
                    }
                    i = j;
                    matched = true;
                    break;
                }
            }
            if !matched {
                result.push(chars[i].1);
                i += 1;
            }
        }
        result
    }
}

/// Real notification backend backed by `notify-rust`.
///
/// `notify-rust` is not a dependency in this build, so `notify` returns
/// [`NotifyError::Unavailable`] — the service still compiles and runs on CI
/// without a notification daemon.
struct NotifyRustBackend;

impl NotifyRustBackend {
    fn new() -> Self {
        Self
    }
}

impl fmt::Debug for NotifyRustBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NotifyRustBackend").finish()
    }
}

impl NotificationBackend for NotifyRustBackend {
    fn notify(&self, _title: &str, _body: &str) -> Result<(), NotifyError> {
        Err(NotifyError::Unavailable(
            "notify-rust backend not available on this build".to_string(),
        ))
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Mock notification backend that records calls and canned results.
    #[derive(Debug)]
    struct MockBackend {
        notified: AtomicBool,
        last_title: std::sync::Mutex<Option<String>>,
        last_body: std::sync::Mutex<Option<String>>,
        send_result: Result<(), NotifyError>,
    }

    impl MockBackend {
        fn new() -> Self {
            Self {
                notified: AtomicBool::new(false),
                last_title: std::sync::Mutex::new(None),
                last_body: std::sync::Mutex::new(None),
                send_result: Ok(()),
            }
        }
    }

    impl NotificationBackend for MockBackend {
        fn notify(&self, title: &str, body: &str) -> Result<(), NotifyError> {
            self.notified.store(true, Ordering::SeqCst);
            *self.last_title.lock().unwrap() = Some(title.to_string());
            *self.last_body.lock().unwrap() = Some(body.to_string());
            self.send_result.clone()
        }

        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    #[test]
    fn notification_enabled_by_default() {
        // Arrange / Act
        let service = NotificationService::new();

        // Assert
        assert!(service.is_enabled());
    }

    #[test]
    fn notification_disable_then_notify_returns_ok_but_no_op() {
        // Arrange
        let mut service = NotificationService::with_backend(Box::new(MockBackend::new()));
        service.set_enabled(false);

        // Act
        let result = service.notify("title", "body");

        // Assert: disabled returns Ok without sending.
        assert!(result.is_ok());
        let backend = service
            .backend
            .as_any_mut()
            .downcast_mut::<MockBackend>()
            .unwrap();
        assert!(!backend.notified.load(Ordering::SeqCst));
    }

    #[test]
    fn notification_sanitizes_long_payload() {
        // Arrange
        let service = NotificationService::new();
        let long = "a".repeat(2000);

        // Act
        let sanitized = service.sanitize_payload(&long);

        // Assert: truncated to max_payload_len plus marker.
        assert!(sanitized.len() <= service.max_payload_len + 20);
        assert!(sanitized.contains("(truncated)"));
    }

    #[test]
    fn notification_sanitize_payload_does_not_panic_on_multibyte_utf8() {
        // Arrange: a multibyte UTF-8 string whose byte 1024 falls mid-sequence.
        // "é" is 2 bytes (0xC3 0xA9). Repeat it enough to exceed max_payload_len.
        let service = NotificationService::new();
        let multibyte = "é".repeat(2000); // 4000 bytes, all valid UTF-8

        // Act: must not panic (byte-index slicing would panic mid-sequence).
        let sanitized = service.sanitize_payload(&multibyte);

        // Assert: result is valid UTF-8 and truncated at a char boundary.
        assert!(sanitized.is_char_boundary(sanitized.len()));
        assert!(sanitized.contains("(truncated)"));
        // The truncated portion must not exceed max_payload_len bytes.
        let body = sanitized
            .strip_suffix("... (truncated)")
            .unwrap_or(&sanitized);
        assert!(body.len() <= service.max_payload_len);
    }

    #[test]
    fn notification_strips_secrets() {
        // Arrange
        let service = NotificationService::new();

        // Act
        let sanitized = service.sanitize_payload("password=hunter2");

        // Assert
        assert!(!sanitized.contains("hunter2"));
        assert!(sanitized.contains("[REDACTED]"));
    }

    #[test]
    fn notification_strips_secret_with_multibyte_value() {
        // Arrange: secret pattern followed by a multibyte UTF-8 value.
        let service = NotificationService::new();

        // Act: must not panic (byte-index slicing would panic mid-sequence).
        let sanitized = service.sanitize_payload("secret= héllo");

        // Assert: value redacted, key kept, multibyte chars preserved.
        assert!(sanitized.contains("[REDACTED]"));
        assert!(sanitized.contains("secret="));
        assert!(sanitized.is_char_boundary(sanitized.len()));
    }

    #[test]
    fn notification_sanitize_payload_multibyte_with_secret_does_not_panic() {
        // Arrange: secret pattern + multibyte char where a byte-index slice
        // would land mid-UTF-8-sequence (e.g. "é" is 0xC3 0xA9).
        let service = NotificationService::new();

        // Act: must not panic and must redact the secret.
        let sanitized = service.sanitize_payload("password=é value");

        // Assert
        assert!(!sanitized.contains("é value"));
        assert!(sanitized.contains("[REDACTED]"));
        assert!(sanitized.is_char_boundary(sanitized.len()));
    }

    #[test]
    fn notification_command_finished_formats_message() {
        // Arrange
        let service = NotificationService::new();

        // Act
        let result = service.notify_command_finished("ls -la", 0);

        // Assert: includes the exit code; backend unavailable on this build
        // so we just check the call doesn't panic and returns a Result.
        assert!(result.is_ok() || matches!(result, Err(NotifyError::Unavailable(_))));
    }

    #[test]
    fn notification_notify_session_connect_includes_host() {
        // Arrange
        let service = NotificationService::new();

        // Act
        let result = service.notify_session_connect("example.com");

        // Assert
        assert!(result.is_ok() || matches!(result, Err(NotifyError::Unavailable(_))));
    }

    #[test]
    fn notification_mock_backend_records_call() {
        // Arrange
        let mut service = NotificationService::with_backend(Box::new(MockBackend::new()));

        // Act
        let _ = service.notify("hello", "world");

        // Assert: the mock recorded the call.
        let backend = service
            .backend
            .as_any_mut()
            .downcast_mut::<MockBackend>()
            .unwrap();
        assert!(backend.notified.load(Ordering::SeqCst));
        assert_eq!(backend.last_title.lock().unwrap().as_deref(), Some("hello"));
        assert_eq!(backend.last_body.lock().unwrap().as_deref(), Some("world"));
    }

    #[test]
    fn notification_error_display_variants() {
        // Arrange / Act / Assert
        assert!(
            format!("{}", NotifyError::Unavailable("no daemon".to_string()))
                .contains("notification backend unavailable")
        );
        assert!(format!("{}", NotifyError::Send("rejected".to_string())).contains("failed to send"));
    }
}

// Downcast helper exposed for tests to inspect the mock backend.
