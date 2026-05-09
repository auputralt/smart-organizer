mod config;
mod dedupe;
mod gui;
mod organizer;
mod watch;

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(
    name = "smart_organizer",
    version,
    about = "Cross-platform file organizer and duplicate finder"
)]
struct Cli {
    /// Enable verbose (debug-level) logging
    #[arg(short, long, global = true)]
    verbose: bool,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Watch a directory and auto-organize new files by extension
    Watch {
        /// Directory to watch (defaults to ~/Downloads)
        #[arg(short, long)]
        dir: Option<PathBuf>,

        /// Seconds to wait for a file to stop growing before moving it
        #[arg(short, long, default_value_t = 2)]
        delay: u64,
    },

    /// Scan a directory recursively for exact duplicate files
    Dedupe {
        /// Directory to scan
        #[arg(short, long)]
        dir: PathBuf,

        /// Delete duplicates automatically (keeps the oldest copy in each group)
        #[arg(long, default_value_t = false)]
        auto_delete: bool,

        /// Show what would be deleted without actually deleting anything
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },
}

fn init_tracing(verbose: bool) {
    let filter = if verbose {
        EnvFilter::new("smart_organizer=debug,warn")
    } else {
        EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| EnvFilter::new("smart_organizer=info"))
    };

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();
}

fn default_watch_dir() -> PathBuf {
    let home_var = if cfg!(target_os = "windows") { "USERPROFILE" } else { "HOME" };
    std::env::var(home_var)
        .ok()
        .map(PathBuf::from)
        .map(|p| p.join("Downloads"))
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| PathBuf::from("."))
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    init_tracing(cli.verbose);

    match cli.command {
        None => gui::run(),
        Some(Commands::Watch { dir, delay }) => {
            let watch_dir = dir.unwrap_or_else(default_watch_dir);
            let _ = watch::run(watch_dir, delay);
            Ok(())
        }
        Some(Commands::Dedupe { dir, auto_delete, dry_run }) => {
            dedupe::run(dir, auto_delete, dry_run)
        }
    }
}
