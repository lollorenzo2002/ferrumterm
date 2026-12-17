//! Productivity features (Step 5.x).
//!
//! - Step 5.1: Command history per session (persisted to disk)
//! - Step 5.2: Smart command autocomplete
//! - Step 5.3: Quick session/server fuzzy search
//! - Step 5.4: Desktop notification on command finish

#![allow(dead_code, unused_imports)]

mod autocomplete;
mod history;
mod notifications;
mod search;

pub use autocomplete::{Autocomplete, AutocompleteSuggestion};
pub use history::CommandHistory;
pub use notifications::NotificationManager;
pub use search::{SearchResult, SessionSearch};
