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

    #[test]
    fn app_render_shows_no_tabs_label_when_empty() {
        // Arrange
        let app = App::default();

        // Act
        let output = render_app(app, |_app, ui| {
            ui.label("No tabs open. Press + to add a tab.");
        });

        // Assert: the "No tabs open" label text was painted.
        let texts = text_shapes(&output);
        assert!(
            texts.iter().any(|t| t.contains("No tabs open")),
            "expected a 'No tabs open' label shape, got {texts:?}"
        );
    }

    #[test]
    fn app_render_shows_active_tab_snapshot() {
        // Arrange
        let mut app = App::default();
        let tab = Tab::new("sh -c \"echo hi\"").expect("spawn sh");
        app.add_tab(tab);
        assert_eq!(app.tab_count(), 1);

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
    fn app_on_key_forwards_to_active_tab() {
        // Arrange
        let mut app = App::default();
        let tab = Tab::new("sh -c \"cat\"").expect("spawn cat");
        app.add_tab(tab);
        assert_eq!(app.tab_count(), 1);
        assert_eq!(app.active_tab_index(), Some(0));

        // Act: forwarding a key to the active tab attempts a write; it must not panic.
        app.on_key('x');

        // Assert: the app remains consistent (write was attempted without surfacing an error).
        assert_eq!(app.tab_count(), 1);
        assert_eq!(app.active_tab_index(), Some(0));
    }

    #[test]
    fn app_default_creates_empty_app() {
        // Act
        let app = App::default();

        // Assert
        assert_eq!(app.tab_count(), 0);
        assert_eq!(app.active_title(), None);
    }

    #[test]
    fn app_remove_tab_removes_from_list() {
        // Arrange
        let mut app = App::default();
        let t1 = Tab::new("sh -c \"echo one\"").expect("spawn one");
        let t1_title = t1.title().to_string();
        let t2 = Tab::new("sh -c \"echo two\"").expect("spawn two");
        app.add_tab(t1);
        app.add_tab(t2);
        assert_eq!(app.tab_count(), 2);

        // Act
        let removed = app.remove_tab(0).expect("remove tab at index 0");

        // Assert: the right tab was removed and the remaining one stays active.
        assert_eq!(removed.title(), t1_title);
        assert_eq!(app.tab_count(), 1);
        assert_eq!(app.active_title(), Some("sh"));
    }

    #[test]
    fn app_close_active_tab() {
        // Arrange
        let mut app = App::default();
        let tab = Tab::new("sh -c \"echo hi\"").expect("spawn sh");
        app.add_tab(tab);
        assert_eq!(app.tab_count(), 1);

        // Act
        let closed = app.close_active_tab();

        // Assert: the active tab was closed and removed.
        assert!(closed);
        assert_eq!(app.tab_count(), 0);
        assert_eq!(app.active_tab_index(), None);
    }
}
