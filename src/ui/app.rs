//! Main UI application (Steps 2.1-2.7).
//!
//! Iced application with tabs, split panes, PTY wiring, settings,
//! workspace persistence, notifications, and Quake console toggle.
//!
//! Uses the `iced::application` builder pattern (Program trait is private).

use crate::pty::new_pty_session;
use crate::ui::layout::{self, Layout, PaneState, SplitDirection};
use crate::ui::settings::{Settings, SettingsMessage, SettingsUI};
use crate::ui::workspace::WorkspaceManager;
use iced::alignment::Horizontal;
use iced::time::Duration;
use iced::widget::{button, column, container, row, text};
use iced::window;
use iced::{Element, Length, Renderer, Subscription, Task, Theme};
use notify_rust::Notification;
use uuid::Uuid;

/// Top-level application messages.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum Message {
    /// Periodic tick (60 Hz) — polls PTY output.
    Tick,
    /// PTY output for a pane (pane_id, bytes).
    PtyOutput(Uuid, Vec<u8>),
    /// New tab with default profile.
    NewTab,
    /// Close the active tab.
    CloseTab,
    /// Split the active pane horizontally.
    SplitHorizontal,
    /// Split the active pane vertically.
    SplitVertical,
    /// Close the active pane.
    ClosePane,
    /// Focus next pane.
    FocusNextPane,
    /// Focus previous pane.
    FocusPrevPane,
    /// Focus next tab.
    NextTab,
    /// Focus previous tab.
    PrevTab,
    /// Switch to a specific tab by index.
    SwitchTab(usize),
    /// Open settings.
    OpenSettings,
    /// Close settings.
    CloseSettings,
    /// Settings message.
    Settings(SettingsMessage),
    /// Quake console toggle.
    ToggleQuake,
}

/// Application state.
#[derive(Default)]
pub struct FerrumApp {
    layout: Layout,
    panes: PaneState,
    settings: Settings,
    settings_ui: SettingsUI,
    workspace_mgr: WorkspaceManager,
    show_settings: bool,
    quake_mode: bool,
    quake_visible: bool,
    next_tab_index: usize,
}

impl FerrumApp {
    pub fn new() -> Result<Self, anyhow::Error> {
        let workspace_mgr = WorkspaceManager::new()?;
        Ok(Self {
            layout: Layout::new(),
            panes: PaneState::new(),
            settings: Settings::new(),
            settings_ui: SettingsUI::new(),
            workspace_mgr,
            show_settings: false,
            quake_mode: false,
            quake_visible: false,
            next_tab_index: 0,
        })
    }

    /// Spawn a new tab with a shell in a PTY.
    fn spawn_tab(&mut self, shell: &str, profile: &str) {
        let id = Uuid::new_v4();
        let title = format!("Terminal {}", self.next_tab_index);
        self.next_tab_index += 1;

        let mut pty = new_pty_session();
        if pty.spawn(shell, None, &[]).is_ok() {
            let cols = 80u16;
            let rows = 24u16;
            let _ = pty.resize(cols, rows);
            self.panes.insert_pty(id, pty);
            self.layout.add_tab(id, title, profile.to_string(), None);
        }
    }

    /// Poll PTY output for all panes in the active tab.
    fn poll_pty_output(&mut self) -> Vec<(Uuid, Vec<u8>)> {
        let mut outputs = Vec::new();
        let pane_ids: Vec<Uuid> = self.layout.active_tab_pane_ids();
        for pane_id in pane_ids {
            if let Some(pty) = self.panes.pty_for(pane_id) {
                match pty.read_output() {
                    Ok(Some(bytes)) => {
                        if !bytes.is_empty() {
                            outputs.push((pane_id, bytes));
                        }
                    }
                    Ok(None) => {}
                    Err(_) => {}
                }
            }
        }
        outputs
    }

    /// Feed PTY output to a pane's terminal.
    fn feed_pty_output(&mut self, pane_id: Uuid, bytes: Vec<u8>) {
        let terminal = self.panes.terminal_for(pane_id, 24, 80);
        terminal.feed(&bytes);
    }

    /// Save the last session on exit.
    fn save_session(&self) -> Result<(), anyhow::Error> {
        self.workspace_mgr.save_last_session(&self.layout)
    }

    /// Restore the last session on launch.
    fn restore_session(&mut self) -> Result<(), anyhow::Error> {
        if let Some(layout) = self.workspace_mgr.load_last_session()? {
            self.layout = layout;
            for pane_id in self.layout.active_tab_pane_ids() {
                let pane = self
                    .layout
                    .active_tab_ref()
                    .and_then(|t| layout::find_pane(&t.root, pane_id));
                if let Some(pane) = pane {
                    let mut pty = new_pty_session();
                    if pty.spawn(&pane.profile, pane.cwd.as_deref(), &[]).is_ok() {
                        let cols = 80u16;
                        let rows = 24u16;
                        let _ = pty.resize(cols, rows);
                        self.panes.insert_pty(pane_id, pty);
                        self.panes
                            .terminal_for(pane_id, rows as usize, cols as usize);
                    }
                }
            }
        }
        Ok(())
    }
}

/// Update function for the iced application.
fn update(state: &mut FerrumApp, message: Message) -> Task<Message> {
    match message {
        Message::Tick => {
            if state.quake_mode && !state.quake_visible {
                return Task::none();
            }

            let outputs = state.poll_pty_output();
            let tasks: Vec<Task<Message>> = outputs
                .into_iter()
                .map(|(pane_id, bytes)| Task::done(Message::PtyOutput(pane_id, bytes)))
                .collect();

            if tasks.is_empty() {
                Task::none()
            } else {
                Task::batch(tasks)
            }
        }
        Message::PtyOutput(pane_id, bytes) => {
            state.feed_pty_output(pane_id, bytes);
            Task::none()
        }
        Message::NewTab => {
            state.spawn_tab("/bin/bash", "bash");
            Task::none()
        }
        Message::CloseTab => {
            if let Some(tab_id) = state.layout.active_tab {
                state.layout.close_tab(&tab_id);
            }
            Task::none()
        }
        Message::SplitHorizontal => {
            let new_id = Uuid::new_v4();
            state
                .layout
                .split_active_pane(SplitDirection::Horizontal, new_id, "bash".into());
            spawn_pty_for_pane(state, new_id);
            Task::none()
        }
        Message::SplitVertical => {
            let new_id = Uuid::new_v4();
            state
                .layout
                .split_active_pane(SplitDirection::Vertical, new_id, "bash".into());
            spawn_pty_for_pane(state, new_id);
            Task::none()
        }
        Message::ClosePane => {
            state.layout.close_active_pane();
            Task::none()
        }
        Message::FocusNextPane => {
            state.layout.focus_next_pane();
            Task::none()
        }
        Message::FocusPrevPane => {
            state.layout.focus_prev_pane();
            Task::none()
        }
        Message::NextTab => {
            state.layout.next_tab();
            Task::none()
        }
        Message::PrevTab => {
            state.layout.prev_tab();
            Task::none()
        }
        Message::SwitchTab(index) => {
            if let Some(tab) = state.layout.tabs.get(index) {
                state.layout.set_active_tab(tab.id);
            }
            Task::none()
        }
        Message::OpenSettings => {
            state.show_settings = true;
            Task::none()
        }
        Message::CloseSettings => {
            state.show_settings = false;
            Task::none()
        }
        Message::Settings(msg) => match msg {
            SettingsMessage::Save => {
                // Apply settings (placeholder).
                Task::none()
            }
            SettingsMessage::Cancel => {
                state.show_settings = false;
                Task::none()
            }
            _ => Task::none(),
        },
        Message::ToggleQuake => {
            state.quake_mode = !state.quake_mode;
            state.quake_visible = state.quake_mode;
            Task::none()
        }
    }
}

/// Spawn a PTY for a newly created pane.
fn spawn_pty_for_pane(state: &mut FerrumApp, pane_id: Uuid) {
    if let Some(tab) = state.layout.active_tab_ref() {
        if layout::find_pane(&tab.root, pane_id).is_some() {
            let mut pty = new_pty_session();
            if pty.spawn("/bin/bash", None, &[]).is_ok() {
                let cols = 80u16;
                let rows = 24u16;
                let _ = pty.resize(cols, rows);
                state.panes.insert_pty(pane_id, pty);
                state
                    .panes
                    .terminal_for(pane_id, rows as usize, cols as usize);
            }
        }
    }
}

/// View function for the iced application.
fn view<'a>(state: &'a FerrumApp) -> Element<'a, Message, Theme, Renderer> {
    if state.show_settings {
        return settings_view(state);
    }

    let content = if state.quake_mode && !state.quake_visible {
        column![text("FerrumTerm (Quake — hidden)").size(18)]
            .align_x(Horizontal::Center)
            .height(Length::Fill)
            .width(Length::Fill)
            .into()
    } else if state.layout.tabs.is_empty() {
        empty_view()
    } else {
        main_view(state)
    };

    let header = header_view(state);

    column![header, content]
        .height(Length::Fill)
        .width(Length::Fill)
        .into()
}

/// Header with tab bar and action buttons.
fn header_view<'a>(state: &'a FerrumApp) -> Element<'a, Message, Theme, Renderer> {
    let mut tab_buttons = row![].spacing(2);

    for (i, tab) in state.layout.tabs.iter().enumerate() {
        let _is_active = state.layout.active_tab == Some(tab.id);
        let btn = button(text(&tab.title))
            .on_press(Message::SwitchTab(i))
            .padding(5);
        tab_buttons = tab_buttons.push(btn);
        let close = button("✕").on_press(Message::CloseTab).padding(2);
        tab_buttons = tab_buttons.push(close);
    }

    let actions = row![
        button("+ New Tab").on_press(Message::NewTab),
        button("Split ━").on_press(Message::SplitHorizontal),
        button("Split ┃").on_press(Message::SplitVertical),
        button("⚙").on_press(Message::OpenSettings),
    ]
    .spacing(5);

    column![
        container(tab_buttons).width(Length::Fill).padding(5),
        container(actions).width(Length::Fill).padding(5),
    ]
    .spacing(0)
    .into()
}

/// Empty state view.
fn empty_view<'a>() -> Element<'a, Message, Theme, Renderer> {
    column![
        text("FerrumTerm").size(32),
        text("No sessions yet. Press + New Tab.").size(16),
    ]
    .align_x(Horizontal::Center)
    .height(Length::Fill)
    .width(Length::Fill)
    .into()
}

/// Main view: tab content with active pane's terminal.
fn main_view<'a>(state: &FerrumApp) -> Element<'a, Message> {
    let Some(tab) = state.layout.active_tab_ref() else {
        return empty_view();
    };

    let content = render_split(&tab.root, state);

    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(10)
        .into()
}

/// Recursively render a split node into Iced widgets.
fn render_split<'a>(node: &layout::SplitNode, state: &FerrumApp) -> Element<'a, Message> {
    match node {
        layout::SplitNode::Terminal(pane) => {
            let _is_active = state.layout.active_pane == Some(pane.id);
            let terminal = state.panes.terminals.get(&pane.id);
            let grid = terminal.map(|t| t.grid());

            let rows: Vec<Element<'_, Message>> = grid
                .map(|g| {
                    g.visible_rows()
                        .iter()
                        .map(|row_cells| {
                            let cells: Vec<Element<'_, Message>> = row_cells
                                .iter()
                                .map(|cell| {
                                    let ch = if cell.ch == ' ' { ' ' } else { cell.ch };
                                    text(ch.to_string()).size(14).into()
                                })
                                .collect();
                            row(cells).spacing(0).into()
                        })
                        .collect()
                })
                .unwrap_or_default();

            let terminal_content = column(rows).height(Length::Fill).width(Length::Fill);

            let pane_view = container(terminal_content)
                .width(Length::Fill)
                .height(Length::Fill);

            pane_view.padding(2).into()
        }
        layout::SplitNode::Split {
            direction,
            children,
            ..
        } => {
            let children_elements: Vec<Element<'_, Message, Theme, Renderer>> =
                children.iter().map(|c| render_split(c, state)).collect();

            let split: Element<'_, Message, Theme, Renderer> = match direction {
                layout::SplitDirection::Horizontal => row(children_elements)
                    .height(Length::Fill)
                    .width(Length::Fill)
                    .into(),
                layout::SplitDirection::Vertical => column(children_elements)
                    .height(Length::Fill)
                    .width(Length::Fill)
                    .into(),
            };

            container(split).padding(2).into()
        }
    }
}

/// Settings view.
fn settings_view<'a>(state: &'a FerrumApp) -> Element<'a, Message, Theme, Renderer> {
    let content = state.settings_ui.view().map(Message::Settings);

    column![
        text("Settings").size(24),
        container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(10),
        row![
            button("Save").on_press(Message::Settings(SettingsMessage::Save)),
            button("Cancel").on_press(Message::CloseSettings),
        ]
        .spacing(10),
    ]
    .spacing(10)
    .padding(20)
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// Subscription for periodic ticks (60 Hz target).
fn subscription(_state: &FerrumApp) -> Subscription<Message> {
    iced::time::every(Duration::from_millis(16)).map(|_| Message::Tick)
}

/// Theme selector.
fn theme(_state: &FerrumApp) -> Theme {
    match _state.settings.appearance.theme.as_str() {
        "Light" => Theme::Light,
        _ => Theme::Dark,
    }
}

/// Entry point: run the iced application.
pub fn run() -> iced::Result {
    iced::application("FerrumTerm", update, view)
        .theme(theme)
        .subscription(subscription)
        .window(window::Settings {
            size: iced::Size::new(1024.0, 768.0),
            ..window::Settings::default()
        })
        .run_with(move || (FerrumApp::new().expect("workspace dir"), Task::none()))
}

/// Send a desktop notification.
pub fn notify(message: &str) {
    let _ = Notification::new()
        .summary("FerrumTerm")
        .body(message)
        .show();
}
