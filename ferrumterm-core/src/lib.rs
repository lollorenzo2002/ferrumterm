//! FerrumTerm core library.
//!
//! Provides PTY-backed terminal tabs, terminal emulation, and the `Pty`
//! abstraction shared by the UI and binary crates.

mod pty;
mod tab;
mod terminal;
mod workspace;

pub use pty::{ClosedPty, Pty, PtyError};
pub use tab::{Tab, TabError};
pub use terminal::Terminal;
pub use workspace::{Pane, SplitDirection, Workspace, WorkspaceError};

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    #[test]
    fn test_uuid_v4_is_not_nil() {
        let id = Uuid::new_v4();
        assert!(!id.is_nil());
    }
}
