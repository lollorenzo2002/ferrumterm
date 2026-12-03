//! [`Workspace`] — a tree of [`Pane`]s holding [`Tab`]s.
//!
//! A workspace is a binary tree of panes. Each leaf holds a single [`Tab`];
//! each internal node splits its children horizontally or vertically. The
//! focused pane is tracked by a path of child indices from the root.

use crate::tab::Tab;
use thiserror::Error;
use uuid::Uuid;

/// Direction in which a pane is split.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitDirection {
    /// Split into left and right panes.
    Horizontal,
    /// Split into top and bottom panes.
    Vertical,
}

/// A node in the workspace pane tree.
#[derive(Debug)]
pub enum Pane {
    /// A leaf holding a single terminal tab.
    Leaf(Tab),
    /// Two child panes stacked left-to-right.
    Horizontal([Box<Pane>; 2]),
    /// Two child panes stacked top-to-bottom.
    Vertical([Box<Pane>; 2]),
}

/// Error type for workspace operations.
#[derive(Debug, Error)]
pub enum WorkspaceError {
    #[error("no focused pane to split")]
    NoFocusedPane,
    #[error("failed to split pane: {0}")]
    SplitFailed(String),
    #[error("pane with id {0} not found")]
    PaneNotFound(Uuid),
}

/// A workspace: a root pane tree plus a focus path.
#[derive(Debug)]
pub struct Workspace {
    root: Option<Pane>,
    focused_path: Vec<usize>,
}

impl Workspace {
    /// Create a new workspace with a single leaf tab as the root.
    pub fn new(tab: Tab) -> Self {
        Self {
            root: Some(Pane::Leaf(tab)),
            focused_path: Vec::new(),
        }
    }

    /// Return an iterator over all panes in the tree (pre-order).
    pub fn iter_panes(&self) -> impl Iterator<Item = &Pane> + '_ {
        PaneIter::new(self.root.as_ref())
    }

    /// Split the currently focused pane into two panes in the given direction.
    ///
    /// Replaces the focused leaf with an internal node containing the original
    /// tab in the first child and a fresh tab running `command` in the second
    /// child. The operation is atomic: the new pane's tab is spawned before
    /// the tree is mutated, so a spawn failure leaves the tree untouched and
    /// returns [`WorkspaceError::SplitFailed`] rather than panicking.
    ///
    /// After the split, focus moves to the newly created pane (the second
    /// child, index `1` of the new internal node).
    ///
    /// Returns an error if there is no focused pane or if spawning the new
    /// pane's tab fails.
    pub fn split_active(
        &mut self,
        direction: SplitDirection,
        command: &str,
    ) -> Result<(), WorkspaceError> {
        let path = self.focused_path.clone();

        // 1. Spawn the new pane's tab BEFORE touching the tree. If spawn
        //    fails, the tree is left untouched and we return SplitFailed.
        let new_tab = Tab::new(command).map_err(|e| WorkspaceError::SplitFailed(e.to_string()))?;

        // 2. Extract the focused leaf tab, replacing it with a non-spawning
        //    placeholder so a later failure cannot panic mid-mutation.
        let tab = self
            .root
            .as_mut()
            .ok_or(WorkspaceError::NoFocusedPane)?
            .take_leaf_at_mut(&path)
            .ok_or(WorkspaceError::NoFocusedPane)?;

        // 3. Build both panes (original leaf first, new tab second).
        let new_pane = match direction {
            SplitDirection::Horizontal => {
                Pane::Horizontal([Box::new(Pane::Leaf(tab)), Box::new(Pane::Leaf(new_tab))])
            }
            SplitDirection::Vertical => {
                Pane::Vertical([Box::new(Pane::Leaf(tab)), Box::new(Pane::Leaf(new_tab))])
            }
        };

        // 4. Mutate the tree once, replacing the placeholder with the internal node.
        self.root
            .as_mut()
            .ok_or(WorkspaceError::NoFocusedPane)?
            .put_child_at_mut(&path, new_pane);

        // Focus the newly created pane (append index 1 to the path).
        self.focused_path = path;
        self.focused_path.push(1);

        Ok(())
    }

    /// Close the pane with the given `id`, removing it from the tree.
    ///
    /// Returns the closed tab if the pane was a leaf. If the pane had a
    /// sibling, the sibling takes its place in the parent. Returns `None` if
    /// no pane with `id` exists.
    pub fn close_pane(&mut self, id: Uuid) -> Option<Tab> {
        let root = self.root.as_mut()?;
        let (tab, path) = root.find_leaf_and_path(id)?;

        // If closing the root leaf, the tree becomes empty.
        if path.is_empty() {
            self.root = None;
            self.focused_path.clear();
            return Some(tab);
        }

        // Navigate to the parent and replace it with the sibling.
        let parent_path = path[..path.len() - 1].to_vec();
        let idx = *path.last()?;
        let sibling_idx = 1 - idx;

        let parent = root.get_child_at_mut(&parent_path)?;
        // Take the sibling out of its slot, leaving a non-spawning placeholder
        // behind. The placeholder is transient: in the next step we overwrite
        // the entire `parent` internal node with the sibling, so the
        // placeholder is dropped along with the old parent.
        //
        // This is safe because `Box<Pane>` is a plain heap move: `Pane` has no
        // `Drop` implementation with side effects, so moving the sibling out
        // and dropping the old parent (with its placeholder) neither leaks
        // resources nor double-frees.
        let sibling = parent.take_child_at(&[sibling_idx])?;
        // Set the parent slot to the sibling directly, so the grandparent now
        // points at the sibling instead of the removed leaf's parent.
        *parent = *sibling;

        // Adjust focus path if it pointed into the removed subtree.
        if self.focused_path.starts_with(&path) {
            self.focused_path = parent_path;
        }

        Some(tab)
    }

    /// Move focus to the next pane in pre-order traversal (wrapping around).
    pub fn focus_next(&mut self) {
        let panes: Vec<(Vec<usize>, &Pane)> = self
            .iter_panes()
            .enumerate()
            .filter_map(|(i, pane)| self.path_to_pane(i).map(|p| (p, pane)))
            .collect();

        if panes.is_empty() {
            return;
        }

        let current_index = panes
            .iter()
            .position(|(p, _)| p == &self.focused_path)
            .unwrap_or(0);
        let next_index = (current_index + 1) % panes.len();
        self.focused_path = panes[next_index].0.clone();
    }

    /// Return a mutable reference to the focused tab, if any.
    pub fn focused_tab_mut(&mut self) -> Option<&mut Tab> {
        let pane = self.root.as_mut()?.get_child_at_mut(&self.focused_path)?;
        match pane {
            Pane::Leaf(tab) => Some(tab),
            _ => None,
        }
    }

    /// Return an immutable reference to the focused tab, if any.
    pub fn focused_tab(&self) -> Option<&Tab> {
        let pane = self.root.as_ref()?.get_child_at(&self.focused_path)?;
        match pane {
            Pane::Leaf(tab) => Some(tab),
            _ => None,
        }
    }

    /// Return `true` if the workspace has no panes.
    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    /// Compute the path to the pane at pre-order `index`.
    fn path_to_pane(&self, index: usize) -> Option<Vec<usize>> {
        let mut counter = 0usize;
        let mut found: Option<Vec<usize>> = None;
        Self::collect_paths(
            self.root.as_ref(),
            &Vec::new(),
            index,
            &mut counter,
            &mut found,
        );
        found
    }

    fn collect_paths(
        node: Option<&Pane>,
        path: &[usize],
        target: usize,
        counter: &mut usize,
        found: &mut Option<Vec<usize>>,
    ) {
        let Some(node) = node else { return };
        match node {
            Pane::Leaf(_) => {
                if *counter == target {
                    *found = Some(path.to_vec());
                    return;
                }
                *counter += 1;
            }
            Pane::Horizontal(children) | Pane::Vertical(children) => {
                for (i, child) in children.iter().enumerate() {
                    let mut next = path.to_vec();
                    next.push(i);
                    Self::collect_paths(Some(child), &next, target, counter, found);
                    if found.is_some() {
                        return;
                    }
                }
            }
        }
    }
}

// --- Pane helper methods ---

impl Pane {
    /// Take the leaf at `path`, replacing it with a placeholder leaf, and
    /// return the original tab.
    fn take_leaf_at_mut(&mut self, path: &[usize]) -> Option<Tab> {
        if path.is_empty() {
            match self {
                Pane::Leaf(tab) => {
                    let old = std::mem::replace(tab, Tab::closed_placeholder(Uuid::new_v4()));
                    Some(old)
                }
                _ => None,
            }
        } else {
            match self {
                Pane::Leaf(_) => None,
                Pane::Horizontal(children) | Pane::Vertical(children) => {
                    let idx = path[0];
                    let child = children.get_mut(idx)?;
                    if path.len() == 1 {
                        match &mut **child {
                            Pane::Leaf(tab) => {
                                let old =
                                    std::mem::replace(tab, Tab::closed_placeholder(Uuid::new_v4()));
                                Some(old)
                            }
                            _ => None,
                        }
                    } else {
                        child.take_leaf_at_mut(&path[1..])
                    }
                }
            }
        }
    }

    /// Put `value` at `path`.
    fn put_child_at_mut(&mut self, path: &[usize], value: Pane) -> Option<()> {
        if path.is_empty() {
            *self = value;
            return Some(());
        }
        match self {
            Pane::Leaf(_) => None,
            Pane::Horizontal(children) | Pane::Vertical(children) => {
                let idx = path[0];
                let child = children.get_mut(idx)?;
                if path.len() == 1 {
                    **child = value;
                    Some(())
                } else {
                    child.put_child_at_mut(&path[1..], value)
                }
            }
        }
    }

    /// Find a leaf with `id`, returning its tab and the path to it.
    fn find_leaf_and_path(&mut self, id: Uuid) -> Option<(Tab, Vec<usize>)> {
        match self {
            Pane::Leaf(tab) if tab.id() == id => {
                let tab = std::mem::replace(tab, Tab::closed_placeholder(Uuid::new_v4()));
                Some((tab, Vec::new()))
            }
            Pane::Leaf(_) => None,
            Pane::Horizontal(children) | Pane::Vertical(children) => {
                for (i, child) in children.iter_mut().enumerate() {
                    if let Some((tab, mut path)) = child.find_leaf_and_path(id) {
                        path.insert(0, i);
                        return Some((tab, path));
                    }
                }
                None
            }
        }
    }

    /// Take the child at `path`, replacing it with a placeholder, and return it.
    fn take_child_at(&mut self, path: &[usize]) -> Option<Box<Pane>> {
        if path.is_empty() {
            return None;
        }
        match self {
            Pane::Leaf(_) => None,
            Pane::Horizontal(children) | Pane::Vertical(children) => {
                let idx = path[0];
                let child = children.get_mut(idx)?;
                if path.len() == 1 {
                    // Replace with a placeholder leaf.
                    let placeholder = Box::new(Pane::Leaf(Tab::closed_placeholder(Uuid::new_v4())));
                    Some(std::mem::replace(child, placeholder))
                } else {
                    child.take_child_at(&path[1..])
                }
            }
        }
    }

    /// Get a reference to the child at `path`.
    fn get_child_at(&self, path: &[usize]) -> Option<&Pane> {
        if path.is_empty() {
            return Some(self);
        }
        match self {
            Pane::Leaf(_) => None,
            Pane::Horizontal(children) | Pane::Vertical(children) => {
                let idx = path[0];
                let child = children.get(idx)?;
                if path.len() == 1 {
                    Some(&**child)
                } else {
                    child.get_child_at(&path[1..])
                }
            }
        }
    }

    /// Get a mutable reference to the child at `path`.
    fn get_child_at_mut(&mut self, path: &[usize]) -> Option<&mut Pane> {
        if path.is_empty() {
            return Some(self);
        }
        match self {
            Pane::Leaf(_) => None,
            Pane::Horizontal(children) | Pane::Vertical(children) => {
                let idx = path[0];
                let child = children.get_mut(idx)?;
                if path.len() == 1 {
                    Some(&mut **child)
                } else {
                    child.get_child_at_mut(&path[1..])
                }
            }
        }
    }
}

/// Pre-order iterator over panes in the tree.
#[derive(Debug, Clone)]
struct PaneIter<'a> {
    // Stack of (children, next_index) for internal nodes whose children
    // still need to be visited.
    stack: Vec<(&'a [Box<Pane>; 2], usize)>,
    current: Option<&'a Pane>,
}

impl<'a> PaneIter<'a> {
    fn new(root: Option<&'a Pane>) -> Self {
        Self {
            stack: Vec::new(),
            current: root,
        }
    }
}

impl<'a> Iterator for PaneIter<'a> {
    type Item = &'a Pane;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            // Yield the current node if it's a leaf (pre-order).
            if let Some(pane) = self.current.take() {
                match pane {
                    Pane::Leaf(_) => return Some(pane),
                    Pane::Horizontal(children) | Pane::Vertical(children) => {
                        // Push children to visit after this node: right first,
                        // then left (so left is popped first).
                        self.stack.push((children, 1));
                        self.current = Some(&children[0]);
                        continue;
                    }
                }
            }

            // Descend to the next pending child.
            if let Some((children, idx)) = self.stack.last_mut() {
                if *idx > 0 {
                    *idx -= 1;
                    self.current = Some(&children[*idx]);
                    continue;
                }
                self.stack.pop();
                continue;
            }

            break;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::Tab;

    fn make_tab() -> Tab {
        Tab::new("sleep 30").expect("spawn sleep")
    }

    #[test]
    fn workspace_new_creates_single_leaf_tab() {
        let tab = make_tab();
        let mut ws = Workspace::new(tab);
        assert_eq!(ws.iter_panes().count(), 1);
        assert!(ws.focused_tab_mut().is_some());
    }

    #[test]
    fn workspace_split_active_creates_two_panes() {
        let mut ws = Workspace::new(make_tab());
        assert!(ws
            .split_active(SplitDirection::Horizontal, "sleep 30")
            .is_ok());
        assert_eq!(ws.iter_panes().count(), 2);
    }

    #[test]
    fn workspace_split_active_focus_lands_on_new_pane() {
        let mut ws = Workspace::new(make_tab());
        let original_id = ws.focused_tab_mut().unwrap().id();
        ws.split_active(SplitDirection::Horizontal, "sleep 30")
            .unwrap();
        // Focus moves to the newly created pane (index 1), not the original leaf.
        let focused_id = ws.focused_tab_mut().unwrap().id();
        assert_ne!(focused_id, original_id);
    }

    #[test]
    fn workspace_split_active_vertical_creates_two_panes() {
        let mut ws = Workspace::new(make_tab());
        assert!(ws
            .split_active(SplitDirection::Vertical, "sleep 30")
            .is_ok());
        assert_eq!(ws.iter_panes().count(), 2);
    }

    #[test]
    fn workspace_close_pane_removes_it() {
        let mut ws = Workspace::new(make_tab());
        ws.split_active(SplitDirection::Horizontal, "sleep 30")
            .unwrap();
        assert_eq!(ws.iter_panes().count(), 2);

        // Close the first leaf pane.
        let id = ws
            .iter_panes()
            .filter_map(|p| match p {
                Pane::Leaf(t) => Some(t.id()),
                _ => None,
            })
            .next()
            .expect("a leaf pane");
        let closed = ws.close_pane(id).expect("close pane");
        assert!(!closed.is_closed());

        // After closing one leaf of a split, the sibling remains as the root.
        assert_eq!(ws.iter_panes().count(), 1);
    }

    #[test]
    fn workspace_close_pane_returns_none_for_unknown_id() {
        let mut ws = Workspace::new(make_tab());
        assert!(ws.close_pane(Uuid::new_v4()).is_none());
    }

    #[test]
    fn workspace_close_pane_empty_tree() {
        let mut ws = Workspace::new(make_tab());
        let id = ws.focused_tab_mut().unwrap().id();
        ws.close_pane(id).expect("close root");
        assert_eq!(ws.iter_panes().count(), 0);
        assert!(ws.focused_tab_mut().is_none());
    }

    #[test]
    fn workspace_focus_next_cycles() {
        let mut ws = Workspace::new(make_tab());
        ws.split_active(SplitDirection::Horizontal, "sleep 30")
            .unwrap();
        let first = ws.focused_tab_mut().map(|t| t.id());
        ws.focus_next();
        let second = ws.focused_tab_mut().map(|t| t.id());
        assert_ne!(first, second);
        ws.focus_next();
        let third = ws.focused_tab_mut().map(|t| t.id());
        assert_eq!(first, third);
    }

    #[test]
    fn workspace_split_active_bounds_validates() {
        let mut ws = Workspace::new(make_tab());
        assert!(ws
            .split_active(SplitDirection::Horizontal, "sleep 30")
            .is_ok());
        assert!(ws
            .split_active(SplitDirection::Vertical, "sleep 30")
            .is_ok());
    }

    #[test]
    fn workspace_focused_tab_mut_returns_active_tab() {
        let mut ws = Workspace::new(make_tab());
        let tab = ws.focused_tab_mut().expect("focused tab");
        assert!(!tab.is_closed());
    }

    #[test]
    fn workspace_iter_panes_pre_order() {
        let mut ws = Workspace::new(make_tab());
        ws.split_active(SplitDirection::Horizontal, "sleep 30")
            .unwrap();
        let panes: Vec<&Pane> = ws.iter_panes().collect();
        assert_eq!(panes.len(), 2); // just the two leaves
                                    // Both should be leaves.
        assert!(matches!(panes[0], Pane::Leaf(_)));
        assert!(matches!(panes[1], Pane::Leaf(_)));
    }

    #[test]
    fn workspace_split_active_on_already_split_focused_pane() {
        // Arrange: an existing split tree with focus on a leaf pane.
        let mut ws = Workspace::new(make_tab());
        let original_id = ws.focused_tab_mut().unwrap().id();
        ws.split_active(SplitDirection::Horizontal, "sleep 30")
            .unwrap();
        // Focus moves to the new right leaf (a different tab).
        let right_id = ws.focused_tab_mut().unwrap().id();
        assert_ne!(right_id, original_id);

        // Act: split the focused leaf pane again (it lives inside an existing split).
        ws.split_active(SplitDirection::Vertical, "sleep 30")
            .unwrap();

        // Assert: focus moves to the newly created pane (a third, different tab),
        // and the focused tab is still a live leaf.
        let focused_id = ws.focused_tab_mut().unwrap().id();
        assert_ne!(focused_id, right_id);
        assert!(!ws.focused_tab_mut().unwrap().is_closed());
    }

    #[test]
    fn workspace_split_active_returns_error_when_empty_workspace() {
        // Arrange: empty workspace (root pane closed).
        let mut ws = Workspace::new(make_tab());
        let id = ws.focused_tab_mut().unwrap().id();
        ws.close_pane(id).expect("close root");
        assert!(ws.is_empty());

        // Act
        let result = ws.split_active(SplitDirection::Horizontal, "sleep 30");

        // Assert: no focused pane to split.
        assert!(matches!(result, Err(WorkspaceError::NoFocusedPane)));
    }

    #[test]
    fn workspace_iter_panes_returns_zero_for_empty_tree() {
        // Arrange: empty workspace (root pane closed).
        let mut ws = Workspace::new(make_tab());
        let id = ws.focused_tab_mut().unwrap().id();
        ws.close_pane(id).expect("close root");

        // Act & Assert
        assert_eq!(ws.iter_panes().count(), 0);
    }

    #[test]
    fn workspace_focused_tab_returns_active_tab_immutable() {
        // Arrange
        let mut ws = Workspace::new(make_tab());
        ws.split_active(SplitDirection::Horizontal, "sleep 30")
            .unwrap();

        // Act: immutable and mutable access to the focused tab.
        let focused_id = {
            let focused_immutable = ws.focused_tab().expect("focused tab");
            focused_immutable.id()
        };
        let focused_mutable = ws.focused_tab_mut().expect("focused tab mut");

        // Assert: immutable access returns the same active tab.
        assert_eq!(focused_id, focused_mutable.id());
    }
}
