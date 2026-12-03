//! [`QuakeConsole`] — a drop-down quake-style console window.
//!
//! The console slides down from the top edge of the screen when toggled and
//! slides back up when hidden. It hosts a single [`Tab`] and is activated via
//! a global hotkey (default Ctrl+Backquote / Ctrl+`).
//!
//! The slide animation is driven by [`show`] being called once per frame:
//! `slide_offset` interpolates toward `target_offset` each frame until they
//! match, giving a smooth drop-down / retract effect.

use eframe::egui;
use ferrumterm_core::Tab;
use global_hotkey::hotkey::{Code, Modifiers};
use thiserror::Error;

/// Error type for quake console operations.
#[derive(Debug, Error)]
pub enum QuakeError {
    #[error("tab error: {0}")]
    Tab(#[from] ferrumterm_core::TabError),
}

/// A keyboard shortcut: modifier keys plus one main key.
///
/// Mirrors [`global_hotkey::hotkey::HotKey`] but is kept independent of the
/// hotkey crate so the UI crate can store and compare combos without pulling
/// the platform hotkey manager into every module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyCombo {
    /// Modifier keys held with the main key.
    pub modifiers: Modifiers,
    /// The main key.
    pub key: Code,
}

impl Default for KeyCombo {
    fn default() -> Self {
        // Default quake hotkey: Ctrl + Backquote (`).
        Self {
            modifiers: Modifiers::CONTROL,
            key: Code::Backquote,
        }
    }
}

impl KeyCombo {
    /// Convert this combo into its serialized string form (e.g.
    /// `"ctrl+backquote"`), mirroring [`global_hotkey::hotkey::HotKey::into_string`].
    pub fn into_string(self) -> String {
        let mut hotkey = String::new();
        if self.modifiers.contains(Modifiers::SHIFT) {
            hotkey.push_str("shift+");
        }
        if self.modifiers.contains(Modifiers::CONTROL) {
            hotkey.push_str("control+");
        }
        if self.modifiers.contains(Modifiers::ALT) {
            hotkey.push_str("alt+");
        }
        if self.modifiers.contains(Modifiers::META) {
            hotkey.push_str("meta+");
        }
        hotkey.push_str(&self.key.to_string());
        hotkey
    }
}

/// A drop-down quake console window.
///
/// The console is top-anchored and borderless. `visible` controls whether it
/// is shown. `slide_offset` is the current vertical offset (negative means
/// hidden above the top edge) and `target_offset` is where it should end up
/// (`0.0` when visible, `-height` when hidden).
pub struct QuakeConsole {
    /// Whether the console is currently visible.
    visible: bool,
    /// Current vertical slide offset in logical pixels.
    slide_offset: f32,
    /// Target vertical slide offset in logical pixels.
    target_offset: f32,
    /// Tab hosted by the console, if any.
    tab: Option<Tab>,
    /// Global hotkey used to toggle the console.
    hotkey: KeyCombo,
    /// Height of the console when shown (logical pixels).
    height: f32,
    /// Slide speed in logical pixels per frame.
    slide_speed: f32,
}

impl QuakeConsole {
    /// Create a new hidden quake console with no tab and the default hotkey
    /// (Ctrl + Backquote).
    pub fn new() -> Self {
        Self {
            visible: false,
            slide_offset: -200.0,
            target_offset: -200.0,
            tab: None,
            hotkey: KeyCombo::default(),
            height: 200.0,
            slide_speed: 20.0,
        }
    }

    /// Toggle visibility of the console.
    pub fn toggle(&mut self) {
        self.visible = !self.visible;
        self.target_offset = if self.visible { 0.0 } else { -self.height };
    }

    /// Show the console (slide down).
    pub fn show(&mut self) {
        if !self.visible {
            self.visible = true;
            self.target_offset = 0.0;
        }
    }

    /// Hide the console (slide up).
    pub fn hide(&mut self) {
        if self.visible {
            self.visible = false;
            self.target_offset = -self.height;
        }
    }

    /// Advance the slide animation by one frame. Returns `true` while the
    /// offset is still moving toward the target.
    pub fn advance_frame(&mut self) -> bool {
        if (self.slide_offset - self.target_offset).abs() < 0.5 {
            self.slide_offset = self.target_offset;
            return false;
        }
        let step = if self.slide_offset > self.target_offset {
            -self.slide_speed
        } else {
            self.slide_speed
        };
        self.slide_offset += step;
        true
    }

    /// Return whether the console is currently visible.
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Return the current slide offset.
    pub fn slide_offset(&self) -> f32 {
        self.slide_offset
    }

    /// Return the target slide offset.
    pub fn target_offset(&self) -> f32 {
        self.target_offset
    }

    /// Set the hosted tab.
    pub fn set_tab(&mut self, tab: Tab) {
        self.tab = Some(tab);
    }

    /// Return a reference to the hosted tab, if any.
    pub fn tab(&self) -> Option<&Tab> {
        self.tab.as_ref()
    }

    /// Set the global hotkey used to toggle the console.
    pub fn set_hotkey(&mut self, hotkey: KeyCombo) {
        self.hotkey = hotkey;
    }

    /// Return the current global hotkey.
    pub fn hotkey(&self) -> KeyCombo {
        self.hotkey
    }

    /// Render the console into `ui` once per frame, advancing the slide
    /// animation. Returns `true` if the console painted anything this frame.
    pub fn render(&mut self, ui: &mut egui::Ui) -> bool {
        self.advance_frame();
        if !self.visible && self.slide_offset <= -self.height {
            return false;
        }
        let rect = egui::Rect::from_min_size(
            egui::pos2(0.0, self.slide_offset),
            egui::vec2(ui.available_width(), self.height),
        );
        egui::Area::new(egui::Id::new("quake_console"))
            .fixed_pos(rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::none()
                    .fill(egui::Color32::from_black_alpha(230))
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.heading("Quake Console");
                        match &self.tab {
                            Some(tab) => ui.monospace(tab.snapshot()),
                            None => ui.label("No tab open."),
                        }
                    });
            });
        true
    }
}

impl Default for QuakeConsole {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quake_console_starts_hidden() {
        // Arrange / Act
        let console = QuakeConsole::new();

        // Assert
        assert!(!console.is_visible());
        assert!(console.slide_offset() < 0.0);
        assert_eq!(console.slide_offset(), console.target_offset());
    }

    #[test]
    fn quake_console_toggle_shows_and_hides() {
        // Arrange
        let mut console = QuakeConsole::new();

        // Act: show
        console.toggle();

        // Assert
        assert!(console.is_visible());
        assert_eq!(console.target_offset(), 0.0);

        // Act: hide
        console.toggle();

        // Assert
        assert!(!console.is_visible());
        assert_eq!(console.target_offset(), -console.height);
    }

    #[test]
    fn quake_console_slide_animation_moves_toward_target() {
        // Arrange
        let mut console = QuakeConsole::new();
        console.show();
        assert!(console.slide_offset() < 0.0);

        // Act: advance several frames
        for _ in 0..20 {
            console.advance_frame();
        }

        // Assert: offset moved up toward 0 (less negative).
        assert!(console.slide_offset() > -console.height);
    }

    #[test]
    fn quake_console_slide_reaches_target() {
        // Arrange
        let mut console = QuakeConsole::new();
        console.show();

        // Act: advance until settled
        for _ in 0..200 {
            if !console.advance_frame() {
                break;
            }
        }

        // Assert: offset equals target exactly once settled.
        assert_eq!(console.slide_offset(), console.target_offset());
        assert_eq!(console.slide_offset(), 0.0);
    }

    #[test]
    fn quake_console_contains_tab() {
        // Arrange
        let mut console = QuakeConsole::new();
        let tab = Tab::new("sleep 30").expect("spawn sleep");

        // Act
        console.set_tab(tab);

        // Assert: after adding a tab, console renders it (snapshot non-empty).
        assert!(console.tab().is_some());
        let snapshot = console.tab().unwrap().snapshot();
        assert!(!snapshot.is_empty());
    }

    #[test]
    fn quake_console_hotkey_change() {
        // Arrange
        let mut console = QuakeConsole::new();
        assert_eq!(
            console.hotkey(),
            KeyCombo {
                modifiers: Modifiers::CONTROL,
                key: Code::Backquote
            }
        );

        // Act
        console.set_hotkey(KeyCombo {
            modifiers: Modifiers::ALT,
            key: Code::KeyQ,
        });

        // Assert
        assert_eq!(
            console.hotkey(),
            KeyCombo {
                modifiers: Modifiers::ALT,
                key: Code::KeyQ
            }
        );
    }
}
