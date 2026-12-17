//! Workspace persistence (Step 2.4).
//!
//! Serialize/deserialize layout + active profiles + cwd to JSON.
//! Saved on exit, restored on launch.

use crate::ui::layout::Layout;
use anyhow::Result;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// A saved workspace (layout only; PTY/terminal state is ephemeral).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Workspace {
    pub name: String,
    pub layout: Layout,
}

impl Workspace {
    pub fn new(name: String, layout: Layout) -> Self {
        Self { name, layout }
    }
}

/// Manager for workspace persistence.
pub struct WorkspaceManager {
    dir: PathBuf,
}

impl WorkspaceManager {
    /// Create a new manager, using the OS config dir (or `data/` next to exe
    /// in portable mode on Windows).
    pub fn new() -> Result<Self> {
        let dir = if cfg!(target_os = "windows") && Path::new("data").exists() {
            // Portable data mode on Windows: data/ next to executable.
            PathBuf::from("data")
        } else if let Some(proj) = ProjectDirs::from("com", "ferrumterm", "FerrumTerm") {
            proj.config_dir().to_path_buf()
        } else {
            std::env::home_dir()
                .map(|h| h.join(".config/ferrumterm"))
                .unwrap_or_else(|| PathBuf::from("."))
        };

        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    /// Path to a specific workspace file.
    fn workspace_path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("workspaces/{}.json", name))
    }

    /// Path to the "last session" file (auto-save on exit).
    fn last_session_path(&self) -> PathBuf {
        self.dir.join("last_session.json")
    }

    /// Save a named workspace.
    pub fn save_workspace(&self, workspace: &Workspace) -> Result<()> {
        let path = self.workspace_path(&workspace.name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(workspace)?;
        fs::write(path, json)?;
        Ok(())
    }

    /// Load a named workspace.
    pub fn load_workspace(&self, name: &str) -> Result<Option<Workspace>> {
        let path = self.workspace_path(name);
        if !path.exists() {
            return Ok(None);
        }
        let json = fs::read_to_string(path)?;
        let workspace: Workspace = serde_json::from_str(&json)?;
        Ok(Some(workspace))
    }

    /// List all saved workspace names.
    pub fn list_workspaces(&self) -> Result<Vec<String>> {
        let ws_dir = self.dir.join("workspaces");
        if !ws_dir.exists() {
            return Ok(Vec::new());
        }
        let mut names = Vec::new();
        for entry in fs::read_dir(ws_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "json") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    names.push(stem.to_string());
                }
            }
        }
        names.sort();
        Ok(names)
    }

    /// Delete a named workspace.
    pub fn delete_workspace(&self, name: &str) -> Result<()> {
        let path = self.workspace_path(name);
        if path.exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    }

    /// Auto-save the last session (layout + active tab/pane).
    pub fn save_last_session(&self, layout: &Layout) -> Result<()> {
        let path = self.last_session_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(layout)?;
        fs::write(path, json)?;
        Ok(())
    }

    /// Load the last session, if any.
    pub fn load_last_session(&self) -> Result<Option<Layout>> {
        let path = self.last_session_path();
        if !path.exists() {
            return Ok(None);
        }
        let json = fs::read_to_string(path)?;
        let layout: Layout = serde_json::from_str(&json)?;
        Ok(Some(layout))
    }

    /// Return the workspace directory path (useful for debugging).
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl Default for WorkspaceManager {
    fn default() -> Self {
        Self::new().expect("failed to create workspace manager")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::layout::{SplitDirection, SplitNode, Tab, TerminalPane};
    use uuid::Uuid;

    #[test]
    fn test_workspace_roundtrip() {
        let id1 = Uuid::new_v4();
        let id2 = Uuid::new_v4();
        let layout = Layout {
            tabs: vec![Tab {
                id: Uuid::new_v4(),
                title: "Test".into(),
                root: SplitNode::Split {
                    direction: SplitDirection::Horizontal,
                    ratios: vec![0.5, 0.5],
                    children: vec![
                        SplitNode::Terminal(TerminalPane::new(
                            id1,
                            "Pane 1".into(),
                            "bash".into(),
                            None,
                        )),
                        SplitNode::Terminal(TerminalPane::new(
                            id2,
                            "Pane 2".into(),
                            "bash".into(),
                            None,
                        )),
                    ],
                },
            }],
            active_tab: None,
            active_pane: Some(id1),
        };

        let ws = Workspace::new("test".into(), layout.clone());
        let json = serde_json::to_string(&ws).unwrap();
        let deserialized: Workspace = serde_json::from_str(&json).unwrap();
        assert_eq!(ws.name, deserialized.name);
        assert_eq!(deserialized.layout.tabs.len(), 1);
        assert_eq!(deserialized.layout.active_pane, Some(id1));
    }
}
