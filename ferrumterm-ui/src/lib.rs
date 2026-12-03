//! FerrumTerm user interface.

mod app;

pub use app::App;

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
