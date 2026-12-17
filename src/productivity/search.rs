//! Quick session/server fuzzy search (Step 5.3).
//!
//! Fuzzy search over all saved sessions/tags/folders with instant connect.

#![allow(dead_code)]

use crate::connection::{ConnectionManager, ConnectionType, SavedConnection};
use fuzzy_matcher::skim::SkimMatcherV2;
use fuzzy_matcher::FuzzyMatcher;
use std::sync::Arc;

/// A search result for a session.
#[derive(Debug, Clone)]
pub struct SearchResult {
    pub connection: SavedConnection,
    pub score: i64,
    pub match_type: MatchType,
}

/// Type of match found.
#[derive(Debug, Clone, PartialEq)]
pub enum MatchType {
    Name,
    Host,
    Tag,
    Folder,
}

/// Quick session/search engine using fuzzy matching.
pub struct SessionSearch {
    matcher: SkimMatcherV2,
    manager: Arc<ConnectionManager>,
}

impl SessionSearch {
    /// Create a new session search engine.
    pub fn new(manager: Arc<ConnectionManager>) -> Self {
        Self {
            matcher: SkimMatcherV2::default(),
            manager,
        }
    }

    /// Search all saved connections by name, host, tags, or folder.
    pub fn search(&self, query: &str) -> Vec<SearchResult> {
        if query.is_empty() {
            return Vec::new();
        }

        let mut results: Vec<SearchResult> = Vec::new();

        for conn in self.manager.saved.values() {
            let mut best_score: Option<i64> = None;
            let mut best_match: Option<MatchType> = None;

            // Search by name
            if let Some(score) = self.matcher.fuzzy_match(&conn.name, query) {
                best_score = Some(score);
                best_match = Some(MatchType::Name);
            }

            // Search by host
            if let Some(score) = self.matcher.fuzzy_match(&conn.host, query) {
                if best_score.is_none_or(|s| score > s) {
                    best_score = Some(score);
                    best_match = Some(MatchType::Host);
                }
            }

            // Search by tags
            for tag in &conn.tags {
                if let Some(score) = self.matcher.fuzzy_match(tag, query) {
                    if best_score.is_none_or(|s| score > s) {
                        best_score = Some(score);
                        best_match = Some(MatchType::Tag);
                    }
                }
            }

            // Search by folder
            if let Some(folder) = &conn.folder {
                if let Some(score) = self.matcher.fuzzy_match(folder, query) {
                    if best_score.is_none_or(|s| score > s) {
                        best_score = Some(score);
                        best_match = Some(MatchType::Folder);
                    }
                }
            }

            if let Some(score) = best_score {
                results.push(SearchResult {
                    connection: conn.clone(),
                    score,
                    match_type: best_match.unwrap_or(MatchType::Name),
                });
            }
        }

        // Sort by score descending
        results.sort_by_key(|a| std::cmp::Reverse(a.score));
        results
    }

    /// Get all saved connections grouped by folder.
    pub fn by_folder(&self) -> Vec<(Option<String>, Vec<&SavedConnection>)> {
        let mut folders: std::collections::BTreeMap<Option<String>, Vec<&SavedConnection>> =
            std::collections::BTreeMap::new();

        for conn in self.manager.saved.values() {
            folders.entry(conn.folder.clone()).or_default().push(conn);
        }

        let mut result: Vec<(Option<String>, Vec<&SavedConnection>)> =
            folders.into_iter().collect();
        result.sort_by_key(|(folder, _)| folder.clone().unwrap_or_default());
        result
    }

    /// Get all tags with connection counts.
    pub fn tags_with_counts(&self) -> Vec<(String, usize)> {
        let mut counts: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();

        for conn in self.manager.saved.values() {
            for tag in &conn.tags {
                *counts.entry(tag.clone()).or_insert(0) += 1;
            }
        }

        counts.into_iter().collect()
    }

    /// Search connections by connection type.
    pub fn by_type(&self, conn_type: ConnectionType) -> Vec<&SavedConnection> {
        self.manager
            .saved
            .values()
            .filter(|c| c.connection_type == conn_type)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn test_manager() -> Arc<ConnectionManager> {
        let mut mgr = ConnectionManager::new();
        let conn1 = SavedConnection {
            id: Uuid::new_v4(),
            name: "web-server-01".to_string(),
            connection_type: ConnectionType::Ssh,
            host: "192.168.1.10".to_string(),
            username: Some("admin".to_string()),
            tags: vec!["web".to_string(), "prod".to_string()],
            folder: Some("servers".to_string()),
            ..Default::default()
        };
        let conn2 = SavedConnection {
            id: Uuid::new_v4(),
            name: "db-server".to_string(),
            connection_type: ConnectionType::Ssh,
            host: "10.0.0.5".to_string(),
            username: Some("root".to_string()),
            tags: vec!["db".to_string(), "prod".to_string()],
            folder: Some("servers".to_string()),
            ..Default::default()
        };
        let conn3 = SavedConnection {
            id: Uuid::new_v4(),
            name: "local-dev".to_string(),
            connection_type: ConnectionType::Ssh,
            host: "localhost".to_string(),
            username: Some("dev".to_string()),
            tags: vec!["dev".to_string(), "local".to_string()],
            folder: Some("development".to_string()),
            ..Default::default()
        };
        mgr.add_connection(conn1);
        mgr.add_connection(conn2);
        mgr.add_connection(conn3);
        Arc::new(mgr)
    }

    #[test]
    fn test_search_by_name() {
        let search = SessionSearch::new(test_manager());
        let results = search.search("web-server");
        assert!(!results.is_empty());
        assert_eq!(results[0].connection.name, "web-server-01");
        assert_eq!(results[0].match_type, MatchType::Name);
    }

    #[test]
    fn test_search_by_host() {
        let search = SessionSearch::new(test_manager());
        let results = search.search("192.168");
        assert!(!results.is_empty());
        assert_eq!(results[0].connection.host, "192.168.1.10");
        assert_eq!(results[0].match_type, MatchType::Host);
    }

    #[test]
    fn test_search_by_tag() {
        let search = SessionSearch::new(test_manager());
        let results = search.search("db");
        // Should match "db-server" via tag "db"
        assert!(!results.is_empty());
        assert!(results.iter().any(|r| r.connection.name == "db-server"));
    }

    #[test]
    fn test_search_by_folder() {
        let search = SessionSearch::new(test_manager());
        let results = search.search("development");
        assert!(!results.is_empty());
        assert_eq!(results[0].connection.name, "local-dev");
        assert_eq!(results[0].match_type, MatchType::Folder);
    }

    #[test]
    fn test_search_empty_query() {
        let search = SessionSearch::new(test_manager());
        let results = search.search("");
        assert!(results.is_empty());
    }

    #[test]
    fn test_by_folder_grouping() {
        let search = SessionSearch::new(test_manager());
        let grouped = search.by_folder();
        assert!(grouped
            .iter()
            .any(|(folder, conns)| { folder.as_deref() == Some("servers") && conns.len() == 2 }));
        assert!(grouped.iter().any(|(folder, conns)| {
            folder.as_deref() == Some("development") && conns.len() == 1
        }));
    }

    #[test]
    fn test_tags_with_counts() {
        let search = SessionSearch::new(test_manager());
        let tags = search.tags_with_counts();
        let prod: Vec<_> = tags.iter().filter(|(t, _)| t == "prod").collect();
        assert_eq!(prod[0].1, 2); // web-server-01 and db-server both have "prod"
    }
}
