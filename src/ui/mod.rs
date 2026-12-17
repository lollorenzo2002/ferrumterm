//! UI layer (Step 1.3 + 1.4).
//!
//! Iced-based rendering of the terminal grid.
//! Wires PTY output → terminal emulation → grid rendering.

use iced::time::Duration;
use iced::widget::{text, Column, Row};
use iced::window;
use iced::{Alignment, Length, Subscription, Task, Theme};

use crate::pty::{new_pty_session, PtySession};
use crate::terminal::Terminal;

/// Top-level Iced application state.
pub struct FerrumApp {
    #[allow(dead_code)]
    title: String,
    pty: Option<Box<dyn PtySession>>,
    terminal: Option<Terminal>,
    shell: Option<String>,
}

impl Default for FerrumApp {
    fn default() -> Self {
        Self {
            title: "FerrumTerm".into(),
            pty: None,
            terminal: None,
            shell: None,
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum Message {
    Tick,
    PtyOutput(Vec<u8>),
    Resize(u32, u32),
}

/// Update function for the iced application.
fn update(state: &mut FerrumApp, message: Message) -> Task<Message> {
    match message {
        Message::Tick => {
            // Spawn PTY on first tick if a shell was requested.
            if state.pty.is_none() {
                if let Some(shell) = state.shell.take() {
                    let mut pty = new_pty_session();
                    if pty.spawn(&shell, None, &[]).is_ok() {
                        let cols = 80u16;
                        let rows = 24u16;
                        let _ = pty.resize(cols, rows);
                        state.pty = Some(pty);
                        state.terminal = Some(Terminal::new(rows as usize, cols as usize));
                    }
                }
            }

            // Read PTY output and feed to terminal.
            if let Some(pty) = state.pty.as_mut() {
                match pty.read_output() {
                    Ok(Some(bytes)) => {
                        if let Some(terminal) = state.terminal.as_mut() {
                            terminal.feed(&bytes);
                        }
                    }
                    Ok(None) => {} // no data available
                    Err(_) => {}   // PTY error
                }
            }

            Task::none()
        }
        Message::PtyOutput(_bytes) => {
            // Handled via Tick polling for now.
            Task::none()
        }
        Message::Resize(_w, _h) => {
            if let Some(terminal) = state.terminal.as_mut() {
                terminal.resize(_h as usize, _w as usize);
            }
            Task::none()
        }
    }
}

/// View function for the iced application.
fn view<'a>(state: &'a FerrumApp) -> Column<'a, Message> {
    let content = if let Some(terminal) = &state.terminal {
        let grid = terminal.grid();
        let rows: Vec<_> = grid
            .visible_rows()
            .iter()
            .map(|row| {
                let cells: Vec<_> = row
                    .iter()
                    .map(|cell| {
                        let ch = if cell.ch == ' ' { ' ' } else { cell.ch };
                        text(ch.to_string()).size(14).into()
                    })
                    .collect();
                Row::with_children(cells).height(Length::Fixed(20.0)).into()
            })
            .collect();
        Column::with_children(rows)
    } else if state.pty.is_none() {
        Column::new().push(text("FerrumTerm — use --shell /bin/bash to start").size(20))
    } else {
        Column::new().push(text("Starting PTY...").size(20))
    };

    content
        .align_x(Alignment::Center)
        .height(Length::Fill)
        .width(Length::Fill)
}

/// Subscription for periodic ticks (60 Hz target).
fn subscription(_state: &FerrumApp) -> Subscription<Message> {
    iced::time::every(Duration::from_millis(16)).map(|_| Message::Tick)
}

/// Entry point: run the iced application with an optional shell.
pub fn run_with_shell(shell: Option<String>) -> iced::Result {
    let app = FerrumApp {
        shell,
        ..Default::default()
    };
    iced::application("FerrumTerm", update, view)
        .theme(|_| Theme::Dark)
        .subscription(subscription)
        .window(window::Settings {
            size: iced::Size::new(1024.0, 768.0),
            ..window::Settings::default()
        })
        .run_with(move || (app, Task::none()))
}

/// Entry point: run the iced application without a shell.
#[allow(dead_code)]
pub fn run() -> iced::Result {
    run_with_shell(None)
}
