//! FerrumTerm entry point.
//!
//! Phase 1-2: PTY + terminal emulation core + UI shell.

mod cli;
mod connection;
mod error;
mod productivity;
mod pty;
mod security;
mod terminal;
mod ui;

use anyhow::Result;
use clap::Parser;
use pty::new_pty_session;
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
        ui::run()?;
        return Ok(());
    }

    if let Some(shell) = cli.shell {
        let mut pty = new_pty_session();
        pty.spawn(&shell, None, &[])?;
        info!("Spawned shell {} on PTY", shell);
        println!("PTY spawned for shell: {}", shell);
    } else {
        println!("FerrumTerm 0.1.0 — terminal emulator (early development)");
        println!("Use --shell /bin/bash to spawn a shell in a PTY.");
        println!("Use --gui to run the graphical application.");
    }

    Ok(())
}
