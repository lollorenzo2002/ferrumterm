//! [`App`] — the egui application shell holding a list of [`Tab`]s.
//!
//! The [`App`] manages a vector of tabs, tracks the active tab, renders the
//! active terminal's snapshot via egui, and forwards keyboard input to the
//! active tab's PTY.

use eframe::egui;
use eframe::App as EframeApp;
use eframe::Frame;
use ferrumterm_core::Tab;

/// The FerrumTerm UI application.
pub struct App {
    tabs: Vec<Tab>,
    active: Option<usize>,
}

impl App {
    /// Create a new app with no tabs.
    pub fn new() -> Self {
        Self {
            tabs: Vec::new(),
            active: None,
        }
    }

    /// Add a tab to the app. If this is the first tab, it becomes active.
    pub fn add_tab(&mut self, tab: Tab) {
        let is_first = self.tabs.is_empty();
        self.tabs.push(tab);
        if is_first {
            self.active = Some(0);
        }
    }

    /// Switch the active tab to the given index.
    ///
    /// Returns `true` if the switch succeeded, `false` if the index is out
    /// of range.
    pub fn switch_tab(&mut self, index: usize) -> bool {
        if index < self.tabs.len() {
            self.active = Some(index);
            true
        } else {
            false
        }
    }

    /// Render the active terminal's snapshot into the given egui UI.
    pub fn render(&mut self, ui: &mut egui::Ui) {
        let Some(active) = self.active else {
            ui.label("No tabs open. Press + to add a tab.");
            return;
        };

        let tab = &self.tabs[active];
        let snapshot = tab.snapshot();

        // Use a monospace font for the terminal grid.
        ui.monospace(snapshot);
    }

    /// Forward a character of input to the active tab's PTY.
    ///
    /// Write errors are logged but not propagated, since `on_key` is a UI
    /// event handler with no meaningful way to surface the error to the
    /// user.
    pub fn on_key(&mut self, ch: char) {
        if let Some(active) = self.active {
            if let Err(e) = self.tabs[active].write_input(ch) {
                tracing::error!(%e, "failed to write input to active tab");
            }
        }
    }

    /// Return the number of tabs.
    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// Return the index of the active tab, if any.
    pub fn active_tab_index(&self) -> Option<usize> {
        self.active
    }

    /// Return the active tab's title, if any.
    pub fn active_title(&self) -> Option<&str> {
        self.active
            .and_then(|i| self.tabs.get(i))
            .map(|t| t.title())
    }

    /// Remove the tab at `index`, dropping its PTY and child process.
    ///
    /// Returns the removed tab, or `None` if the index is out of range.
    /// If the removed tab was active, the active index is reset to `None`
    /// (or to the next available tab).
    pub fn remove_tab(&mut self, index: usize) -> Option<Tab> {
        let tab = self.tabs.remove(index);
        match self.active {
            Some(active) if active == index => {
                if self.tabs.is_empty() {
                    self.active = None;
                } else if active >= self.tabs.len() {
                    self.active = Some(self.tabs.len() - 1);
                } else {
                    self.active = Some(active);
                }
            }
            Some(active) if active > index => {
                self.active = Some(active - 1);
            }
            _ => {}
        }
        Some(tab)
    }

    /// Close and remove the currently active tab.
    ///
    /// Returns `true` if a tab was closed and removed, `false` if there is
    /// no active tab.
    pub fn close_active_tab(&mut self) -> bool {
        let Some(index) = self.active else {
            return false;
        };
        self.tabs[index].close();
        self.remove_tab(index).is_some()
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

    #[test]
    fn app_new_creates_empty_tab_list() {
        let app = App::new();
        assert_eq!(app.tab_count(), 0);
        assert_eq!(app.active_tab_index(), None);
    }

    #[test]
    fn app_add_tab_adds_a_tab() {
        let mut app = App::new();
        // Tab::new spawns a real PTY; use a command that exits quickly.
        let tab = Tab::new("sh -c \"echo hi\"").expect("spawn sh");
        app.add_tab(tab);
        assert_eq!(app.tab_count(), 1);
        assert_eq!(app.active_tab_index(), Some(0));
    }

    #[test]
    fn app_add_tab_first_becomes_active() {
        let mut app = App::new();
        let t1 = Tab::new("sh -c \"echo one\"").expect("spawn one");
        let t2 = Tab::new("sh -c \"echo two\"").expect("spawn two");
        app.add_tab(t1);
        app.add_tab(t2);
        assert_eq!(app.active_tab_index(), Some(0));
        assert_eq!(app.active_title(), Some("sh"));
    }

    #[test]
    fn app_switch_tab_changes_active_tab() {
        let mut app = App::new();
        let t1 = Tab::new("sh -c \"echo one\"").expect("spawn one");
        let t2 = Tab::new("sh -c \"echo two\"").expect("spawn two");
        app.add_tab(t1);
        app.add_tab(t2);

        assert!(app.switch_tab(1));
        assert_eq!(app.active_tab_index(), Some(1));

        assert!(!app.switch_tab(99));
        assert_eq!(app.active_tab_index(), Some(1));
    }
}
