//! FerrumTerm entry point.
//!
//! Phase 1-6: Full terminal emulator with PTY, UI, connections, security,
//! productivity, updater, and packaging support.

use anyhow::Result;
use clap::Parser;
use ferrumterm::new_pty_session;
use tracing::info;

#[derive(Parser, Debug)]
#[command(author, version, about = "FerrumTerm — a fast, modern terminal emulator", long_about = None)]
struct Cli {
    /// Enable verbose logging
    #[arg(short, long, global = true)]
    verbose: bool,

    /// Shell to spawn (e.g. /bin/bash)
    #[arg(short, long)]
    shell: Option<String>,

    /// Run the GUI application
    #[arg(long)]
    gui: bool,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt::init();
    info!("FerrumTerm starting");

    if cli.gui {
        info!("Starting GUI");
        ferrumterm::run()?;
        return Ok(());
    }

    if let Some(shell) = cli.shell {
        let mut pty = new_pty_session();
        pty.spawn(&shell, None, &[])?;
        info!("Spawned shell {} on PTY", shell);
        println!("PTY spawned for shell: {}", shell);
    } else {
        println!(
            "FerrumTerm {} — terminal emulator (early development)",
            ferrumterm::CURRENT_VERSION
        );
        println!("Use --shell /bin/bash to spawn a shell in a PTY.");
        println!("Use --gui to run the graphical application.");
    }

    Ok(())
}
