//! FerrumTerm settings.

mod config;

pub use config::{
    AppConfig, AppearanceSettings, BehaviorSettings, ColorTheme, ConfigError, PaneConfig,
    SerialConnectionConfig, SerialNewline, SerialParity, SessionConfig, TelnetConnectionConfig,
    TmuxConnectionConfig, WorkspaceConfig,
};

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Placeholder {
        value: u32,
    }

    #[test]
    fn test_toml_roundtrip() {
        let p = Placeholder { value: 42 };
        let serialized = toml::to_string(&p).expect("serialize to toml");
        let deserialized: Placeholder = toml::from_str(&serialized).expect("deserialize from toml");
        assert_eq!(p, deserialized);
    }
}
