//! FerrumTerm user interface.

mod app;
mod split_pane;

pub use app::App;
pub use split_pane::{SplitPane, TabBar};

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Placeholder {
        value: u32,
    }

    #[test]
    fn test_serde_derive_compiles() {
        let p = Placeholder { value: 42 };
        assert_eq!(p.value, 42);
    }
}
