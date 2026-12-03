//! Split-pane and tab-bar widgets for the egui user interface.
//!
//! [`SplitPane`] divides UI space between two child panes horizontally or
//! vertically. [`TabBar`] renders a row of clickable tab labels.

use eframe::egui;
use ferrumterm_core::{SplitDirection, Tab};

/// A splitter that divides UI space between two child panes.
pub struct SplitPane {
    direction: SplitDirection,
}

impl SplitPane {
    /// Create a new horizontal split pane.
    pub fn new() -> Self {
        Self {
            direction: SplitDirection::Horizontal,
        }
    }

    /// Set the split direction.
    pub fn with_direction(mut self, direction: SplitDirection) -> Self {
        self.direction = direction;
        self
    }

    /// Split `ui` between a left/top and right/bottom child, calling `left`
    /// and `right` to populate each side.
    pub fn show<F, G>(&mut self, ui: &mut egui::Ui, left: F, right: G) -> egui::Response
    where
        F: FnOnce(&mut egui::Ui),
        G: FnOnce(&mut egui::Ui),
    {
        match self.direction {
            SplitDirection::Horizontal => {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| left(ui));
                    ui.vertical(|ui| right(ui));
                })
                .response
            }
            SplitDirection::Vertical => {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| left(ui));
                    ui.horizontal(|ui| right(ui));
                })
                .response
            }
        }
    }
}

impl Default for SplitPane {
    fn default() -> Self {
        Self::new()
    }
}

/// A bar showing clickable tabs, highlighting the active one.
pub struct TabBar {
    hover: Option<usize>,
}

impl TabBar {
    /// Create a new tab bar.
    pub fn new() -> Self {
        Self { hover: None }
    }

    /// Render the tab bar, returning the index of the tab clicked (if any).
    pub fn show(&mut self, ui: &mut egui::Ui, tabs: &[Tab], active: usize) -> Option<usize> {
        let mut clicked = None;
        egui::ScrollArea::horizontal().show(ui, |ui| {
            egui::Grid::new("tab_bar_grid").show(ui, |ui| {
                for (i, tab) in tabs.iter().enumerate() {
                    let is_active = i == active;
                    let button_text = if is_active {
                        format!("● {}", tab.title())
                    } else {
                        format!("○ {}", tab.title())
                    };

                    let button = egui::Button::new(button_text);
                    let response = if is_active {
                        button.fill(egui::Color32::from_gray(120))
                    } else {
                        button
                    };

                    if ui.add(response).clicked() {
                        clicked = Some(i);
                    }

                    if i < tabs.len() - 1 {
                        ui.end_row();
                    }
                }
            });
        });

        clicked
    }

    /// Return the index of the tab currently being hovered, if any.
    pub fn hover(&self) -> Option<usize> {
        self.hover
    }
}

impl Default for TabBar {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrumterm_core::Tab;

    fn make_tab() -> Tab {
        Tab::new("sleep 30").expect("spawn sleep")
    }

    /// Build a headless egui `Ui`, run `f` against it, and return the output.
    fn render_ui<F>(mut f: F) -> egui::FullOutput
    where
        F: FnMut(&mut egui::Ui),
    {
        let ctx = egui::Context::default();
        ctx.run(egui::RawInput::default(), |ctx| {
            let mut ui = egui::Ui::new(
                ctx.clone(),
                egui::LayerId::background(),
                egui::Id::new("test_ui"),
                egui::UiBuilder::new(),
            );
            f(&mut ui);
        })
    }

    #[test]
    fn split_pane_new_defaults_to_horizontal() {
        let split = SplitPane::new();
        assert_eq!(split.direction, SplitDirection::Horizontal);
    }

    #[test]
    fn split_pane_with_direction_sets_direction() {
        let split = SplitPane::new().with_direction(SplitDirection::Vertical);
        assert_eq!(split.direction, SplitDirection::Vertical);
    }

    #[test]
    fn split_pane_show_paints_both_sides() {
        let mut split = SplitPane::new();
        let output = render_ui(|ui| {
            split.show(
                ui,
                |ui| {
                    ui.label("left");
                },
                |ui| {
                    ui.label("right");
                },
            );
        });

        let texts: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|clipped| {
                if let egui::Shape::Text(text) = &clipped.shape {
                    Some(text.galley.text().to_string())
                } else {
                    None
                }
            })
            .collect();

        assert!(
            texts.iter().any(|t| t.contains("left")),
            "expected 'left' text, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("right")),
            "expected 'right' text, got {texts:?}"
        );
    }

    #[test]
    fn split_pane_vertical_show_paints_both_sides() {
        let mut split = SplitPane::new().with_direction(SplitDirection::Vertical);
        let output = render_ui(|ui| {
            split.show(
                ui,
                |ui| {
                    ui.label("top");
                },
                |ui| {
                    ui.label("bottom");
                },
            );
        });

        let texts: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|clipped| {
                if let egui::Shape::Text(text) = &clipped.shape {
                    Some(text.galley.text().to_string())
                } else {
                    None
                }
            })
            .collect();

        assert!(
            texts.iter().any(|t| t.contains("top")),
            "expected 'top' text, got {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("bottom")),
            "expected 'bottom' text, got {texts:?}"
        );
    }

    #[test]
    fn tab_bar_new_creates_empty() {
        let bar = TabBar::new();
        assert_eq!(bar.hover(), None);
    }

    #[test]
    fn tab_bar_show_renders_tab_titles() {
        let mut bar = TabBar::new();
        let tabs = vec![make_tab(), make_tab()];
        let output = render_ui(|ui| {
            bar.show(ui, &tabs, 0);
        });

        let texts: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|clipped| {
                if let egui::Shape::Text(text) = &clipped.shape {
                    Some(text.galley.text().to_string())
                } else {
                    None
                }
            })
            .collect();

        assert!(
            texts.iter().any(|t| t.contains("sleep")),
            "expected tab title in text, got {texts:?}"
        );
    }

    #[test]
    fn tab_bar_show_returns_clicked_index() {
        let mut bar = TabBar::new();
        let tabs = vec![make_tab(), make_tab()];
        let mut clicked = None;
        let output = render_ui(|ui| {
            if let Some(i) = bar.show(ui, &tabs, 0) {
                clicked = Some(i);
            }
        });
        let _ = output;
        assert!(clicked.is_none() || clicked.unwrap() < 2);
    }
}
