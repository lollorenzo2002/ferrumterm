//! FerrumTerm — terminal application entry point.

use clap::App as ClapApp;
use ferrumterm_ui::App;

fn main() {
    let matches = ClapApp::new("ferrumterm")
        .version("0.1.0")
        .about("PTY-backed terminal emulator")
        .arg(
            clap::Arg::with_name("command")
                .short("c")
                .long("command")
                .value_name("COMMAND")
                .help(
                    "Command to run in an additional tab (default: none, uses initial sleep tab)",
                ),
        )
        .arg(
            clap::Arg::with_name("connect")
                .short("C")
                .long("connect")
                .value_name("USER@HOST:PORT")
                .help("Connect to an SSH host and open a shell tab"),
        )
        .arg(
            clap::Arg::with_name("serial")
                .long("serial")
                .value_name("PORT:BAUD")
                .help("Open a serial tab on PORT at BAUD (e.g. /dev/ttyS0:9600)"),
        )
        .arg(
            clap::Arg::with_name("telnet")
                .long("telnet")
                .value_name("HOST:PORT")
                .help("Open a telnet tab to HOST:PORT (cleartext, see M-06)"),
        )
        .arg(
            clap::Arg::with_name("tmux")
                .long("tmux")
                .value_name("SESSION")
                .help("Open a tmux tab attached to SESSION"),
        )
        .get_matches();

    let mut app = App::new();

    // Register the global hotkey (default Ctrl+Backquote / Ctrl+` for quake
    // toggle). This may fail on headless/Wayland systems without X11; that is
    // not fatal — the quake console can still be toggled via the UI.
    if let Err(e) = app.register_hotkey() {
        tracing::warn!(%e, "global hotkey not registered; quake toggle unavailable");
    }

    // If a command was provided, add it as a new pane (splits the active pane).
    if let Some(command) = matches.value_of("command") {
        if let Err(e) = app.add_tab(command) {
            tracing::error!(%e, "failed to add tab");
        }
    }

    // If an SSH connect spec was provided, parse `user@host:port` and add an
    // SSH tab. The port is validated by `add_ssh_tab` (security condition M-01).
    if let Some(spec) = matches.value_of("connect") {
        if let Some((user, host_port)) = spec.split_once('@') {
            if let Some((host, port_str)) = host_port.split_once(':') {
                if let Ok(port) = port_str.parse::<u16>() {
                    if let Err(e) = app.add_ssh_tab(host, port, user) {
                        tracing::error!(%e, "failed to add ssh tab");
                    }
                } else {
                    tracing::error!(port_str, "invalid SSH port in --connect value");
                }
            } else {
                tracing::error!(host_port, "invalid --connect value: expected host:port");
            }
        } else {
            tracing::error!(spec, "invalid --connect value: expected user@host:port");
        }
    }

    // If a serial spec was provided, parse `PORT:BAUD` and add a serial tab.
    if let Some(spec) = matches.value_of("serial") {
        if let Some((port, baud_str)) = spec.split_once(':') {
            if let Ok(baud) = baud_str.parse::<u32>() {
                if let Err(e) = app.add_serial_tab(port, baud) {
                    tracing::error!(%e, "failed to add serial tab");
                }
            } else {
                tracing::error!(baud_str, "invalid serial baud in --serial value");
            }
        } else {
            tracing::error!(spec, "invalid --serial value: expected PORT:BAUD");
        }
    }

    // If a telnet spec was provided, parse `HOST:PORT` and add a telnet tab.
    if let Some(spec) = matches.value_of("telnet") {
        if let Some((host, port_str)) = spec.split_once(':') {
            if let Ok(port) = port_str.parse::<u16>() {
                // Security condition M-06: surface a cleartext warning before
                // establishing the telnet connection.
                tracing::warn!(
                    host = %host,
                    port = port,
                    "telnet cleartext warning: telnet transmits all data, \
                     including credentials, in cleartext with no encryption; \
                     do not use over untrusted networks"
                );
                if let Err(e) = app.add_telnet_tab(host, port) {
                    tracing::error!(%e, "failed to add telnet tab");
                }
            } else {
                tracing::error!(port_str, "invalid telnet port in --telnet value");
            }
        } else {
            tracing::error!(spec, "invalid --telnet value: expected HOST:PORT");
        }
    }

    // If a tmux session was provided, add a tmux tab attached to it.
    if let Some(session) = matches.value_of("tmux") {
        if let Err(e) = app.add_tmux_tab(session) {
            tracing::error!(%e, "failed to add tmux tab");
        }
    }

    let native_options = eframe::NativeOptions::default();
    let _ = eframe::run_native(
        "ferrumterm",
        native_options,
        Box::new(|_cc| Ok(Box::new(app))),
    );
}
