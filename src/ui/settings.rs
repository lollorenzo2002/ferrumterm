//! Settings screens (Step 2.5).
//!
//! Appearance, profiles, shortcuts, themes, plugins/providers.

use iced::widget::{button, column, container, row, text, text_input};
use iced::{Element, Length};

/// Appearance settings.
#[derive(Debug, Clone, Default)]
pub struct AppearanceSettings {
    pub theme: String,
    pub font_family: String,
    pub font_size: f32,
    pub opacity: f32,
    pub blur: bool,
}

impl AppearanceSettings {
    pub fn new() -> Self {
        Self {
            theme: "Dark".into(),
            font_family: "Monospace".into(),
            font_size: 14.0,
            opacity: 1.0,
            blur: false,
        }
    }
}

/// Shell profile.
#[derive(Debug, Clone, Default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub shell: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub env: Vec<(String, String)>,
}

impl Profile {
    pub fn new(id: String, name: String, shell: String) -> Self {
        Self {
            id,
            name,
            shell,
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
        }
    }
}

/// All settings.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    pub appearance: AppearanceSettings,
    pub profiles: Vec<Profile>,
    pub font_size: f32,
    pub opacity: f32,
}

impl Settings {
    pub fn new() -> Self {
        Self {
            appearance: AppearanceSettings::new(),
            profiles: Vec::new(),
            font_size: 14.0,
            opacity: 1.0,
        }
    }
}

/// Message for settings UI.
#[derive(Debug, Clone)]
pub enum SettingsMessage {
    TabSwitched(usize),
    ThemeChanged(String),
    FontSizeChanged(String),
    OpacityChanged(String),
    ProfileNameChanged(usize, String),
    ProfileShellChanged(usize, String),
    AddProfile,
    RemoveProfile(usize),
    Save,
    Cancel,
}

/// Settings UI state.
#[derive(Debug, Clone, Default)]
pub struct SettingsUI {
    pub settings: Settings,
    pub active_tab: usize,
    pub new_profile_name: String,
    pub new_profile_shell: String,
}

impl SettingsUI {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn view(&self) -> Element<'_, SettingsMessage> {
        let tabs = row![
            settings_tab("Appearance", 0, self.active_tab == 0),
            settings_tab("Profiles", 1, self.active_tab == 1),
            settings_tab("Shortcuts", 2, self.active_tab == 2),
            settings_tab("Themes", 3, self.active_tab == 3),
            settings_tab("Plugins", 4, self.active_tab == 4),
        ]
        .spacing(2);

        let content = match self.active_tab {
            0 => self.appearance_view(),
            1 => self.profiles_view(),
            _ => text("Coming soon").into(),
        };

        column![tabs, content].spacing(10).padding(20).into()
    }

    fn appearance_view(&self) -> Element<'_, SettingsMessage> {
        let theme_row = row![
            text("Theme:").width(Length::FillPortion(1)),
            text_input::TextInput::new("Dark", &self.settings.appearance.theme)
                .on_input(SettingsMessage::ThemeChanged)
                .width(Length::FillPortion(2)),
        ]
        .spacing(10);

        let font_row = row![
            text("Font size:").width(Length::FillPortion(1)),
            text_input::TextInput::new(
                &self.settings.font_size.to_string(),
                &self.settings.font_size.to_string()
            )
            .on_input(SettingsMessage::FontSizeChanged)
            .width(Length::FillPortion(2)),
        ]
        .spacing(10);

        let opacity_row = row![
            text("Opacity:").width(Length::FillPortion(1)),
            text_input::TextInput::new(
                &self.settings.opacity.to_string(),
                &self.settings.opacity.to_string()
            )
            .on_input(SettingsMessage::OpacityChanged)
            .width(Length::FillPortion(2)),
        ]
        .spacing(10);

        column![theme_row, font_row, opacity_row].spacing(15).into()
    }

    fn profiles_view(&self) -> Element<'_, SettingsMessage> {
        let mut rows = column![];
        rows = rows.push(text("Profiles").size(18));

        for (i, profile) in self.settings.profiles.iter().enumerate() {
            rows = rows.push(
                row![
                    text_input::TextInput::new(&profile.name, &profile.name)
                        .on_input(move |v| SettingsMessage::ProfileNameChanged(i, v)),
                    text_input::TextInput::new(&profile.shell, &profile.shell)
                        .on_input(move |v| SettingsMessage::ProfileShellChanged(i, v)),
                    button("Remove").on_press(SettingsMessage::RemoveProfile(i)),
                ]
                .spacing(10),
            );
        }

        rows = rows.push(
            row![
                text_input::TextInput::new("Name", &self.new_profile_name)
                    .on_input(|v| SettingsMessage::ProfileNameChanged(usize::MAX, v)),
                text_input::TextInput::new("Shell", &self.new_profile_shell)
                    .on_input(|v| SettingsMessage::ProfileShellChanged(usize::MAX, v)),
                button("Add").on_press(SettingsMessage::AddProfile),
            ]
            .spacing(10),
        );

        rows = rows.push(
            row![
                button("Save").on_press(SettingsMessage::Save),
                button("Cancel").on_press(SettingsMessage::Cancel),
            ]
            .spacing(10),
        );

        rows.spacing(10).into()
    }
}

fn settings_tab(
    label: &'static str,
    index: usize,
    active: bool,
) -> Element<'static, SettingsMessage> {
    let btn = button(text(label)).on_press(SettingsMessage::TabSwitched(index));
    let _ = active; // styling handled by theme
    container(btn).width(Length::FillPortion(1)).into()
}
