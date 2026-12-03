//! FerrumTerm — terminal application entry point.

use clap::App as ClapApp;
use ferrumterm_core::Tab;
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
                .help("Command to run in the initial tab (default: user's shell)"),
        )
        .get_matches();

    let command = matches.value_of("command").unwrap_or("sh");

    let mut app = App::new();
    let tab = Tab::new(command).expect("failed to spawn initial tab");
    app.add_tab(tab);

    let native_options = eframe::NativeOptions::default();
    let _ = eframe::run_native(
        "ferrumterm",
        native_options,
        Box::new(|_cc| Ok(Box::new(app))),
    );
}
