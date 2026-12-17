//! Command history per session (Step 5.1).
//!
//! Persists command history to disk, supports up/down recall,
//! reverse search (Ctrl+R), and per-session history files.

#![allow(dead_code)]

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};

/// Maximum number of history entries to keep per session.
const MAX_HISTORY_ENTRIES: usize = 1000;

/// A single command history entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub command: String,
    pub timestamp: u64,
    pub session_id: String,
    pub exit_code: Option<i32>,
}

/// Command history manager for a single session.
#[derive(Debug, Clone, Default)]
pub struct CommandHistory {
    entries: VecDeque<HistoryEntry>,
    position: Option<usize>, // Current position in history for up/down recall
    session_id: String,
    max_entries: usize,
    history_dir: PathBuf,
}

impl CommandHistory {
    /// Create a new command history for the given session.
    pub fn new(session_id: String) -> Result<Self> {
        let history_dir = Self::history_dir()?;
        fs::create_dir_all(&history_dir)?;
        Ok(Self {
            entries: VecDeque::new(),
            position: None,
            session_id,
            max_entries: MAX_HISTORY_ENTRIES,
            history_dir,
        })
    }

    /// Get the directory where history files are stored.
    fn history_dir() -> Result<PathBuf> {
        let proj = ProjectDirs::from("com", "ferrumterm", "FerrumTerm")
            .ok_or_else(|| anyhow::anyhow!("cannot determine project dirs"))?;
        Ok(proj.config_dir().join("history"))
    }

    /// Path to the history file for this session.
    fn history_file_path(&self) -> PathBuf {
        self.history_dir.join(format!("{}.json", self.session_id))
    }

    /// Add a command to the history.
    pub fn add(&mut self, command: &str, exit_code: Option<i32>) {
        if command.trim().is_empty() {
            return;
        }

        let entry = HistoryEntry {
            command: command.to_string(),
            timestamp: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            session_id: self.session_id.clone(),
            exit_code,
        };

        // Remove duplicate if it exists
        if let Some(pos) = self.entries.iter().position(|e| e.command == command) {
            self.entries.remove(pos);
        }

        self.entries.push_back(entry);

        // Trim to max entries
        while self.entries.len() > self.max_entries {
            self.entries.pop_front();
        }

        // Reset position
        self.position = None;

        // Persist to disk
        let _ = self.save();
    }

    /// Get the previous history entry (up arrow).
    pub fn previous(&mut self) -> Option<String> {
        if self.entries.is_empty() {
            return None;
        }

        match self.position {
            None => {
                self.position = Some(self.entries.len() - 1);
            }
            Some(pos) if pos > 0 => {
                self.position = Some(pos - 1);
            }
            Some(_) => {
                // Already at the oldest entry
            }
        }

        self.position
            .and_then(|p| self.entries.get(p).map(|e| e.command.clone()))
    }

    /// Get the next history entry (down arrow).
    pub fn next(&mut self) -> Option<String> {
        match self.position {
            Some(pos) if pos + 1 < self.entries.len() => {
                self.position = Some(pos + 1);
                self.entries
                    .get(self.position.unwrap_or(0))
                    .map(|e| e.command.clone())
            }
            Some(_pos) => {
                // At the newest entry, clear position
                self.position = None;
                None
            }
            None => None,
        }
    }

    /// Reset history navigation position.
    pub fn reset_position(&mut self) {
        self.position = None;
    }

    /// Reverse search (Ctrl+R): find the most recent entry containing the query.
    pub fn reverse_search(&self, query: &str) -> Option<String> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.command.contains(query))
            .map(|e| e.command.clone())
    }

    /// Get all history entries (newest first).
    pub fn entries(&self) -> Vec<&HistoryEntry> {
        let mut v: Vec<&HistoryEntry> = self.entries.iter().collect();
        v.reverse();
        v
    }

    /// Save history to disk.
    pub fn save(&self) -> Result<()> {
        let path = self.history_file_path();
        let json = serde_json::to_string_pretty(&self.entries)?;
        fs::write(path, json)?;
        Ok(())
    }

    /// Load history from disk for this session.
    pub fn load(&mut self) -> Result<()> {
        let path = self.history_file_path();
        if !path.exists() {
            return Ok(());
        }
        let json = fs::read_to_string(path)?;
        let entries: Vec<HistoryEntry> = serde_json::from_str(&json)?;
        self.entries = entries.into_iter().collect();
        self.position = None;
        Ok(())
    }

    /// Return the number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the history is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_history_add_and_previous() {
        let mut history = CommandHistory::new("test-session-1".to_string()).unwrap();
        history.add("ls -la", Some(0));
        history.add("cd /tmp", Some(0));
        history.add("pwd", Some(0));

        assert_eq!(history.len(), 3);

        // Up arrow: most recent first
        assert_eq!(history.previous(), Some("pwd".to_string()));
        assert_eq!(history.previous(), Some("cd /tmp".to_string()));
        assert_eq!(history.previous(), Some("ls -la".to_string()));
        assert_eq!(history.previous(), Some("ls -la".to_string())); // stays at oldest
    }

    #[test]
    fn test_history_next() {
        let mut history = CommandHistory::new("test-session-2".to_string()).unwrap();
        history.add("echo hello", Some(0));

        history.previous();
        assert_eq!(history.next(), None); // back to empty
    }

    #[test]
    fn test_history_reverse_search() {
        let mut history = CommandHistory::new("test-session-3".to_string()).unwrap();
        history.add("git commit", Some(0));
        history.add("git push", Some(0));
        history.add("cargo build", Some(0));

        assert_eq!(history.reverse_search("git"), Some("git push".to_string()));
        assert_eq!(
            history.reverse_search("cargo"),
            Some("cargo build".to_string())
        );
        assert_eq!(history.reverse_search("nonexistent"), None);
    }

    #[test]
    fn test_history_dedupe() {
        let mut history = CommandHistory::new("test-session-4".to_string()).unwrap();
        history.add("ls", Some(0));
        history.add("ls", Some(0));
        history.add("ls", Some(0));

        assert_eq!(history.len(), 1);
    }

    #[test]
    fn test_history_ignore_empty() {
        let mut history = CommandHistory::new("test-session-5".to_string()).unwrap();
        history.add("", Some(0));
        history.add("   ", Some(0));
        history.add("ls", Some(0));

        assert_eq!(history.len(), 1);
    }
}
