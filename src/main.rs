//! The `mothtrap` binary: the client CLI of Mothtrap.

use std::process::ExitCode;

use clap::FromArgMatches;
use clap::error::ErrorKind;
use mothtrap_cli::cli::{Cli, GlobalArgs};
use mothtrap_cli::error::Error;
use mothtrap_cli::guard::{self, Invocation};
use mothtrap_cli::output::{self, Output};
use mothtrap_cli::registry;

fn main() -> ExitCode {
    let invocation = Invocation::new(std::env::args_os());
    let mut root = registry::command();
    if let Some(error) = guard::in_server_image() {
        return fail(&invocation, &root, &error);
    }
    let parsed = root
        .try_get_matches_from_mut(std::env::args_os())
        .and_then(|matches| Cli::from_arg_matches(&matches));
    match parsed {
        Ok(cli) => run(cli, &invocation, &mut root),
        Err(error) => report(&error, &invocation, &root),
    }
}

fn run(cli: Cli, invocation: &Invocation, root: &mut clap::Command) -> ExitCode {
    if cli.version {
        output::line(&format!("mothtrap {}", env!("CARGO_PKG_VERSION")));
        return ExitCode::SUCCESS;
    }
    match cli.command {
        Some(command) => mothtrap_cli::execute(&command, cli.global),
        None => report(
            &root.error(ErrorKind::MissingSubcommand, "no command given"),
            invocation,
            root,
        ),
    }
}

/// Reports a clap error. The help text goes out as clap writes it, with the
/// exit code of clap. Each other error goes into the envelope with exit 2.
fn report(error: &clap::Error, invocation: &Invocation, root: &clap::Command) -> ExitCode {
    if matches!(
        error.kind(),
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
    ) {
        // The exit code tells the result. A failed write to a closed pipe changes nothing.
        let _ = error.print();
        return ExitCode::from(u8::try_from(error.exit_code()).unwrap_or(2));
    }
    let container = std::env::var(guard::CONTAINER_ENV).ok();
    let error = guard::from_clap(error, invocation, root, container.as_deref());
    fail(invocation, root, &error)
}

/// Writes an error that comes before a command runs, with the output rules of
/// section 3.1 of the plan.
fn fail(invocation: &Invocation, root: &clap::Command, error: &Error) -> ExitCode {
    let output = Output::detect(&GlobalArgs {
        json: invocation.json_flag(),
        ..GlobalArgs::default()
    });
    output.failure(&invocation.envelope_command(root), error);
    ExitCode::from(error.exit_code())
}
