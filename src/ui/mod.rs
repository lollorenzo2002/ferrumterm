//! UI layer (Steps 2.1-2.7).
//!
//! Iced-based tabs, splits, workspace persistence, settings,
//! notifications, and Quake console.

#![allow(dead_code)]

pub mod app;
pub mod layout;
pub mod settings;
pub mod workspace;

pub use app::run;
