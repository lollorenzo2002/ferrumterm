//! Layout engine (Step 2.1).
//!
//! Recursive split tree: Tabs → Splits → Terminals.
//! Handles focus tracking and layout mutations (split, close, resize).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

/// Direction of a split.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SplitDirection {
    /// Split side-by-side (left/right).
    Horizontal,
    /// Split top/bottom.
    Vertical,
}

/// A node in the recursive split tree.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SplitNode {
    /// A terminal pane leaf.
    Terminal(TerminalPane),
    /// A split containing child nodes.
    Split {
        direction: SplitDirection,
        /// Ratios for each child (sums to 1.0). When empty, equal splits.
        ratios: Vec<f32>,
        children: Vec<SplitNode>,
    },
}

/// A terminal pane leaf.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalPane {
    pub id: Uuid,
    pub title: String,
    pub profile: String,
    pub cwd: Option<String>,
}

impl TerminalPane {
    pub fn new(id: Uuid, title: String, profile: String, cwd: Option<String>) -> Self {
        Self {
            id,
            title,
            profile,
            cwd,
        }
    }
}

/// A tab containing a split tree root.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tab {
    pub id: Uuid,
    pub title: String,
    pub root: SplitNode,
}

/// The full layout: ordered tabs with active tab/pane tracking.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Layout {
    pub tabs: Vec<Tab>,
    pub active_tab: Option<Uuid>,
    pub active_pane: Option<Uuid>,
}

impl Layout {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add_tab(&mut self, id: Uuid, title: String, profile: String, cwd: Option<String>) {
        let root = SplitNode::Terminal(TerminalPane::new(id, title.clone(), profile, cwd));
        let tab = Tab { id, title, root };
        self.tabs.push(tab);
        self.active_tab = Some(id);
        self.active_pane = Some(id);
    }

    /// Close a tab by ID. Removes it and retargets active state.
    pub fn close_tab(&mut self, id: &Uuid) {
        if let Some(pos) = self.tabs.iter().position(|t| &t.id == id) {
            self.tabs.remove(pos);
        }
        // Retarget active tab.
        if self.active_tab == Some(*id) {
            self.active_tab = self.tabs.first().map(|t| t.id);
            if let Some(tab_id) = self.active_tab {
                self.active_pane = self
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .and_then(|t| first_pane_id(&t.root));
            } else {
                self.active_pane = None;
            }
        }
    }

    /// Split the currently focused pane.
    pub fn split_active_pane(&mut self, direction: SplitDirection, new_id: Uuid, profile: String) {
        let Some(tab_id) = self.active_tab else {
            return;
        };
        let Some(pane_id) = self.active_pane else {
            return;
        };
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) else {
            return;
        };

        let new_pane = SplitNode::Terminal(TerminalPane::new(
            new_id,
            format!("Terminal {}", new_id),
            profile,
            None,
        ));

        if let Some(node) = find_node_mut(&mut tab.root, pane_id) {
            match node {
                SplitNode::Terminal(old_pane) => {
                    let old_id = old_pane.id;
                    let old_profile = old_pane.profile.clone();
                    let old_cwd = old_pane.cwd.clone();
                    *node = SplitNode::Split {
                        direction,
                        ratios: vec![0.5, 0.5],
                        children: vec![
                            SplitNode::Terminal(TerminalPane::new(
                                old_id,
                                old_pane.title.clone(),
                                old_profile,
                                old_cwd,
                            )),
                            new_pane,
                        ],
                    };
                }
                SplitNode::Split { .. } => {
                    // Splitting a split: replace the target pane with a split containing it + new pane.
                    *node = SplitNode::Split {
                        direction,
                        ratios: vec![0.5, 0.5],
                        children: vec![
                            std::mem::replace(
                                node,
                                SplitNode::Terminal(TerminalPane::new(
                                    pane_id,
                                    String::new(),
                                    String::new(),
                                    None,
                                )),
                            ),
                            new_pane,
                        ],
                    };
                }
            }
        }
        self.active_pane = Some(new_id);
    }

    /// Close the currently focused pane. If it was in a split, remove it from the split.
    pub fn close_active_pane(&mut self) {
        let Some(tab_id) = self.active_tab else {
            return;
        };
        let Some(pane_id) = self.active_pane else {
            return;
        };
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) else {
            return;
        };

        let removed = remove_node(&mut tab.root, pane_id);

        // If the tab has no more panes, close the tab.
        if !has_panes(&tab.root) {
            self.close_tab(&tab_id);
            return;
        }

        // If a split now has only one child, collapse it.
        collapse_splits(&mut tab.root);

        // Retarget active pane to first available.
        self.active_pane = first_pane_id(&tab.root);
        let _ = removed;
    }

    /// Set the focused pane by ID (within the active tab).
    pub fn focus_pane(&mut self, pane_id: Uuid) {
        let Some(tab_id) = self.active_tab else {
            return;
        };
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        if pane_exists(&tab.root, pane_id) {
            self.active_pane = Some(pane_id);
        }
    }

    /// Move focus to the next pane in the active tab.
    pub fn focus_next_pane(&mut self) {
        let Some(tab_id) = self.active_tab else {
            return;
        };
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) else {
            return;
        };
        let panes: Vec<Uuid> = pane_ids(&tab.root);
        if panes.is_empty() {
            return;
        }
        let current = self.active_pane;
        let next = match current {
            Some(id) => {
                let pos = panes.iter().position(|p| *p == id);
                match pos {
                    Some(p) => panes[(p + 1) % panes.len()],
                    None => panes[0],
                }
            }
            None => panes[0],
        };
        self.active_pane = Some(next);
    }

    /// Move focus to the previous pane in the active tab.
    pub fn focus_prev_pane(&mut self) {
        let Some(tab_id) = self.active_tab else {
            return;
        };
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) else {
            return;
        };
        let panes: Vec<Uuid> = pane_ids(&tab.root);
        if panes.is_empty() {
            return;
        }
        let current = self.active_pane;
        let next = match current {
            Some(id) => {
                let pos = panes.iter().position(|p| *p == id);
                match pos {
                    Some(0) => panes[panes.len() - 1],
                    Some(p) => panes[p - 1],
                    None => panes[0],
                }
            }
            None => panes[0],
        };
        self.active_pane = Some(next);
    }

    /// Set active tab by ID.
    pub fn set_active_tab(&mut self, tab_id: Uuid) {
        if self.tabs.iter().any(|t| t.id == tab_id) {
            self.active_tab = Some(tab_id);
            let tab = self.tabs.iter().find(|t| t.id == tab_id).unwrap();
            self.active_pane = first_pane_id(&tab.root);
        }
    }

    /// Move to next tab.
    pub fn next_tab(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        let current = self.active_tab;
        let next = match current {
            Some(id) => {
                let pos = self.tabs.iter().position(|t| t.id == id);
                match pos {
                    Some(p) if p + 1 < self.tabs.len() => self.tabs[p + 1].id,
                    _ => self.tabs[0].id,
                }
            }
            None => self.tabs[0].id,
        };
        self.set_active_tab(next);
    }

    /// Move to previous tab.
    pub fn prev_tab(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        let current = self.active_tab;
        let next = match current {
            Some(id) => {
                let pos = self.tabs.iter().position(|t| t.id == id);
                match pos {
                    Some(0) => self.tabs[self.tabs.len() - 1].id,
                    Some(p) => self.tabs[p - 1].id,
                    None => self.tabs[0].id,
                }
            }
            None => self.tabs[0].id,
        };
        self.set_active_tab(next);
    }

    /// Return the active tab, if any.
    pub fn active_tab_ref(&self) -> Option<&Tab> {
        self.active_tab
            .and_then(|id| self.tabs.iter().find(|t| t.id == id))
    }

    /// Return all pane IDs in the active tab, in tree order.
    pub fn active_tab_pane_ids(&self) -> Vec<Uuid> {
        self.active_tab_ref()
            .map(|t| pane_ids(&t.root))
            .unwrap_or_default()
    }
}

/// Find a pane by ID and return a mutable reference to its node.
fn find_node_mut(node: &mut SplitNode, id: Uuid) -> Option<&mut SplitNode> {
    match node {
        SplitNode::Terminal(pane) if pane.id == id => Some(node),
        SplitNode::Terminal(_) => None,
        SplitNode::Split { children, .. } => {
            for child in children.iter_mut() {
                if let Some(found) = find_node_mut(child, id) {
                    return Some(found);
                }
            }
            None
        }
    }
}

/// Remove a pane node by ID from the tree, returning true if removed.
fn remove_node(node: &mut SplitNode, id: Uuid) -> bool {
    match node {
        SplitNode::Terminal(pane) if pane.id == id => {
            *node = SplitNode::Terminal(TerminalPane {
                id: Uuid::nil(),
                title: String::new(),
                profile: String::new(),
                cwd: None,
            });
            true
        }
        SplitNode::Split { children, .. } => {
            // Remove the child matching id, or recurse.
            let mut removed_any = false;
            children.retain_mut(|child| match child {
                SplitNode::Terminal(pane) => {
                    if pane.id == id {
                        removed_any = true;
                        false
                    } else {
                        true
                    }
                }
                SplitNode::Split { .. } => {
                    let removed = remove_node(child, id);
                    removed_any |= removed;
                    true
                }
            });
            removed_any
        }
        _ => false,
    }
}

/// Collapse splits that have only one child.
fn collapse_splits(node: &mut SplitNode) {
    if let SplitNode::Split { children, .. } = node {
        // First recurse into children.
        for child in children.iter_mut() {
            collapse_splits(child);
        }
        // Remove dead terminals (nil id).
        children.retain(|c| match c {
            SplitNode::Terminal(pane) => pane.id != Uuid::nil(),
            SplitNode::Split { .. } => true,
        });
        // If only one child remains, replace this split with that child.
        if children.len() == 1 {
            let only = children.remove(0);
            *node = only;
        }
    }
}

/// Check if the tree contains any panes.
fn has_panes(node: &SplitNode) -> bool {
    match node {
        SplitNode::Terminal(pane) => pane.id != Uuid::nil(),
        SplitNode::Split { children, .. } => children.iter().any(has_panes),
    }
}

/// Check if a pane ID exists in the tree.
fn pane_exists(node: &SplitNode, id: Uuid) -> bool {
    match node {
        SplitNode::Terminal(pane) => pane.id == id,
        SplitNode::Split { children, .. } => children.iter().any(|c| pane_exists(c, id)),
    }
}

/// Collect all pane IDs in tree order.
fn pane_ids(node: &SplitNode) -> Vec<Uuid> {
    match node {
        SplitNode::Terminal(pane) => {
            if pane.id != Uuid::nil() {
                vec![pane.id]
            } else {
                Vec::new()
            }
        }
        SplitNode::Split { children, .. } => {
            let mut ids = Vec::new();
            for child in children {
                ids.extend(pane_ids(child));
            }
            ids
        }
    }
}

/// Return the first pane ID in tree order.
fn first_pane_id(node: &SplitNode) -> Option<Uuid> {
    let ids = pane_ids(node);
    ids.first().copied()
}

/// Find a TerminalPane by ID in a split tree (public for use by the app).
pub fn find_pane(node: &SplitNode, id: Uuid) -> Option<&TerminalPane> {
    match node {
        SplitNode::Terminal(pane) if pane.id == id => Some(pane),
        SplitNode::Terminal(_) => None,
        SplitNode::Split { children, .. } => {
            for child in children {
                if let Some(found) = find_pane(child, id) {
                    return Some(found);
                }
            }
            None
        }
    }
}

/// Runtime state (not serialized): PTY sessions and terminal emulators per pane.
#[derive(Default)]
pub struct PaneState {
    pub ptys: HashMap<Uuid, Box<dyn crate::pty::PtySession>>,
    pub terminals: HashMap<Uuid, crate::terminal::Terminal>,
}

impl PaneState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Get or create a terminal for a pane.
    pub fn terminal_for(
        &mut self,
        pane_id: Uuid,
        rows: usize,
        cols: usize,
    ) -> &mut crate::terminal::Terminal {
        self.terminals
            .entry(pane_id)
            .or_insert_with(|| crate::terminal::Terminal::new(rows, cols))
    }

    /// Get the PTY for a pane.
    pub fn pty_for(&mut self, pane_id: Uuid) -> Option<&mut Box<dyn crate::pty::PtySession>> {
        self.ptys.get_mut(&pane_id)
    }

    /// Insert a PTY for a pane.
    pub fn insert_pty(&mut self, pane_id: Uuid, pty: Box<dyn crate::pty::PtySession>) {
        self.ptys.insert(pane_id, pty);
    }
}
