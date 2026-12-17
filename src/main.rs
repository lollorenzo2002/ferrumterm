mod cli;
mod error;

use anyhow::Result;
use clap::Parser;
use tracing::info;

#[derive(Parser, Debug)]
#[command(author, version, about = "FerrumTerm — a fast, modern terminal emulator", long_about = None)]
struct Cli {
    /// Enable verbose logging
    #[arg(short, long, global = true)]
    verbose: bool,
}

fn main() -> Result<()> {
    let _cli = Cli::parse();
    tracing_subscriber::fmt::init();
    info!("FerrumTerm starting");
    println!("FerrumTerm 0.1.0 — terminal emulator (early development)");
    Ok(())
}
