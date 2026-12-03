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
        .get_matches();

    let mut app = App::new();

    // If a command was provided, add it as a new pane (splits the active pane).
    if let Some(command) = matches.value_of("command") {
        if let Err(e) = app.add_tab(command) {
            tracing::error!(%e, "failed to add tab");
        }
    }

    let native_options = eframe::NativeOptions::default();
    let _ = eframe::run_native(
        "ferrumterm",
        native_options,
        Box::new(|_cc| Ok(Box::new(app))),
    );
}
