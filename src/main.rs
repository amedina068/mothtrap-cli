//! The `mothtrap` binary: the client CLI of Mothtrap.

mod cli;
mod output;

use std::process::ExitCode;

use clap::{CommandFactory, Parser, error::ErrorKind};

use crate::cli::Cli;

fn main() -> ExitCode {
    match Cli::try_parse() {
        Ok(cli) => run(&cli),
        Err(error) => report(&error),
    }
}

fn run(cli: &Cli) -> ExitCode {
    if cli.version {
        output::line(&format!("mothtrap {}", env!("CARGO_PKG_VERSION")));
        return ExitCode::SUCCESS;
    }
    report(&Cli::command().error(ErrorKind::MissingSubcommand, "no command given"))
}

/// Prints a clap error, or the help text, and returns the exit code of clap:
/// 0 for `--help`, 2 for a usage error.
fn report(error: &clap::Error) -> ExitCode {
    // The exit code tells the result. A failed write to a closed pipe changes nothing.
    let _ = error.print();
    ExitCode::from(u8::try_from(error.exit_code()).unwrap_or(2))
}
