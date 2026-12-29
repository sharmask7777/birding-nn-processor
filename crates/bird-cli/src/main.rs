#![forbid(unsafe_code)]
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::redundant_pub_crate,
    clippy::large_enum_variant
)]
//! `birdproc` command-line interface.

mod args;
mod doctor_cmd;
mod exit;
mod finish_cmd;
mod models_cmd;
mod paths;
mod prepare_cmd;
mod presets_cmd;
mod recipe;
mod sidecar;

use std::process::ExitCode;

use clap::Parser;

use crate::args::{Cli, Command};
use crate::exit::{CliError, EXIT_OK};

fn dispatch() -> Result<(), CliError> {
    let cli = Cli::parse();
    match &cli.command {
        Command::Models(args) => models_cmd::run(args),
        Command::Presets(args) => presets_cmd::run(args),
        Command::Doctor(args) => doctor_cmd::run(args),
        Command::Finish(args) => finish_cmd::run(args),
        Command::Prepare(args) => prepare_cmd::run(args),
    }
}

fn main() -> ExitCode {
    match dispatch() {
        Ok(()) => ExitCode::from(EXIT_OK),
        Err(err) => {
            eprintln!("error: {err}");
            err.exit_code()
        }
    }
}
