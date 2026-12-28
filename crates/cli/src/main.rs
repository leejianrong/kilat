// Copyright 2026 Freefall contributors
// SPDX-License-Identifier: Apache-2.0

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "freefall", version, about = "Open computer-use agent")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Capture one frame and perform a test click and type, to diagnose the backend.
    Probe,
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Command::Probe => {
            eprintln!("probe: no backend implemented yet");
            std::process::exit(1);
        }
    }
}
