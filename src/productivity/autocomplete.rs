//! Smart command autocomplete (Step 5.2).
//!
//! Suggests commands from history + common commands + profile-specific commands.
//! Supports tab completion.

#![allow(dead_code)]

use crate::productivity::history::CommandHistory;
use fuzzy_matcher::skim::SkimMatcherV2;
use fuzzy_matcher::FuzzyMatcher;

/// A single autocomplete suggestion.
#[derive(Debug, Clone)]
pub struct AutocompleteSuggestion {
    pub text: String,
    pub score: i64,
}

/// Smart command autocomplete engine.
pub struct Autocomplete {
    matcher: SkimMatcherV2,
    common_commands: Vec<String>,
    profile_commands: Vec<String>,
}

impl Default for Autocomplete {
    fn default() -> Self {
        Self::new()
    }
}

impl Autocomplete {
    /// Create a new autocomplete engine.
    pub fn new() -> Self {
        Self {
            matcher: SkimMatcherV2::default(),
            common_commands: vec![
                "ls".to_string(),
                "cd".to_string(),
                "pwd".to_string(),
                "mkdir".to_string(),
                "rm".to_string(),
                "cp".to_string(),
                "mv".to_string(),
                "cat".to_string(),
                "grep".to_string(),
                "find".to_string(),
                "ps".to_string(),
                "kill".to_string(),
                "systemctl".to_string(),
                "docker".to_string(),
                "kubectl".to_string(),
                "git".to_string(),
                "cargo".to_string(),
                "npm".to_string(),
                "node".to_string(),
                "python".to_string(),
                "pip".to_string(),
                "ssh".to_string(),
                "scp".to_string(),
                "rsync".to_string(),
                "vim".to_string(),
                "nano".to_string(),
                "emacs".to_string(),
                "tmux".to_string(),
                "screen".to_string(),
                "htop".to_string(),
                "df".to_string(),
                "du".to_string(),
                "free".to_string(),
                "top".to_string(),
            ],
            profile_commands: Vec::new(),
        }
    }

    /// Set profile-specific commands.
    pub fn with_profile_commands(mut self, commands: Vec<String>) -> Self {
        self.profile_commands = commands;
        self
    }

    /// Get autocomplete suggestions for the given input.
    /// Returns suggestions sorted by relevance score.
    pub fn suggest(&self, input: &str, history: &CommandHistory) -> Vec<AutocompleteSuggestion> {
        if input.is_empty() {
            return Vec::new();
        }

        let mut suggestions: Vec<AutocompleteSuggestion> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

        // Search common commands
        for cmd in &self.common_commands {
            if cmd.starts_with(input) && seen.insert(cmd.clone()) {
                suggestions.push(AutocompleteSuggestion {
                    text: cmd.clone(),
                    score: 1000,
                });
            }
        }

        // Search profile commands
        for cmd in &self.profile_commands {
            if cmd.starts_with(input) && seen.insert(cmd.clone()) {
                suggestions.push(AutocompleteSuggestion {
                    text: cmd.clone(),
                    score: 900,
                });
            }
        }

        // Search history using fuzzy matching
        for entry in history.entries() {
            if entry.command.starts_with(input) && seen.insert(entry.command.clone()) {
                let score = self.matcher.fuzzy_match(&entry.command, input).unwrap_or(0);
                suggestions.push(AutocompleteSuggestion {
                    text: entry.command.clone(),
                    score: 500 + score,
                });
            }
        }

        // Sort by score descending
        suggestions.sort_by_key(|a| std::cmp::Reverse(a.score));

        suggestions
    }

    /// Get fuzzy search results for the given query across all commands.
    pub fn fuzzy_search(
        &self,
        query: &str,
        history: &CommandHistory,
    ) -> Vec<AutocompleteSuggestion> {
        if query.is_empty() {
            return Vec::new();
        }

        let mut suggestions: Vec<AutocompleteSuggestion> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

        // Search common commands
        for cmd in &self.common_commands {
            if let Some(score) = self.matcher.fuzzy_match(cmd, query) {
                if seen.insert(cmd.clone()) {
                    suggestions.push(AutocompleteSuggestion {
                        text: cmd.clone(),
                        score: 1000 + score,
                    });
                }
            }
        }

        // Search profile commands
        for cmd in &self.profile_commands {
            if let Some(score) = self.matcher.fuzzy_match(cmd, query) {
                if seen.insert(cmd.clone()) {
                    suggestions.push(AutocompleteSuggestion {
                        text: cmd.clone(),
                        score: 900 + score,
                    });
                }
            }
        }

        // Search history
        for entry in history.entries() {
            if let Some(score) = self.matcher.fuzzy_match(&entry.command, query) {
                if seen.insert(entry.command.clone()) {
                    suggestions.push(AutocompleteSuggestion {
                        text: entry.command.clone(),
                        score: 500 + score,
                    });
                }
            }
        }

        suggestions.sort_by_key(|a| std::cmp::Reverse(a.score));
        suggestions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_autocomplete_prefix_match() {
        let autocomplete = Autocomplete::new();
        let history = CommandHistory::new("test-session".to_string()).unwrap();

        let suggestions = autocomplete.suggest("gi", &history);
        assert!(!suggestions.is_empty());
        assert!(suggestions.iter().any(|s| s.text == "git"));
    }

    #[test]
    fn test_autocomplete_history_match() {
        let mut history = CommandHistory::new("test-session".to_string()).unwrap();
        history.add("docker ps", Some(0));
        history.add("docker images", Some(0));

        let autocomplete = Autocomplete::new();
        let suggestions = autocomplete.suggest("doc", &history);
        assert!(suggestions.iter().any(|s| s.text == "docker ps"));
        assert!(suggestions.iter().any(|s| s.text == "docker images"));
    }

    #[test]
    fn test_autocomplete_empty_input() {
        let autocomplete = Autocomplete::new();
        let history = CommandHistory::new("test-session".to_string()).unwrap();
        let suggestions = autocomplete.suggest("", &history);
        assert!(suggestions.is_empty());
    }

    #[test]
    fn test_autocomplete_no_matches() {
        let autocomplete = Autocomplete::new();
        let history = CommandHistory::new("test-session".to_string()).unwrap();
        let suggestions = autocomplete.suggest("zzzqwerty", &history);
        assert!(suggestions.is_empty());
    }

    #[test]
    fn test_fuzzy_search() {
        let autocomplete = Autocomplete::new();
        let mut history = CommandHistory::new("test-session".to_string()).unwrap();
        history.add("kubectl get pods", Some(0));

        let suggestions = autocomplete.fuzzy_search("kctl pod", &history);
        assert!(!suggestions.is_empty());
        assert!(suggestions.iter().any(|s| s.text == "kubectl get pods"));
    }
}
