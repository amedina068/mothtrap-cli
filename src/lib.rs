//! The client CLI of Mothtrap, the self-hosted error tracker.
//!
//! The `mothtrap` binary parses the arguments with [`cli::Cli`] and calls
//! [`execute`]. Each command returns its `data` or an [`error::Error`], and
//! [`output::Output`] writes the result.

pub mod cli;
pub mod client;
pub mod commands;
pub mod config;
pub mod error;
pub mod output;

use std::process::ExitCode;

use crate::cli::{Command, GlobalArgs};
use crate::commands::Context;
use crate::config::Flags;
use crate::error::{Error, Kind};
use crate::output::Output;

/// Runs one command with the global flags and returns the exit code.
pub fn execute(command: &Command, global: GlobalArgs) -> ExitCode {
    let output = Output::detect(&global);
    let context = Context {
        flags: Flags {
            url: global.url,
            token: global.token,
            project: None,
        },
        output,
    };

    let (name, result) = match command {
        Command::Api(args) => (commands::api::COMMAND, block_on(commands::api::run(args, &context))),
    };

    match result {
        Ok(data) => {
            context.output.success(name, data);
            ExitCode::SUCCESS
        }
        Err(error) => {
            context.output.failure(name, &error);
            ExitCode::from(error.exit_code())
        }
    }
}

/// Runs a future on a runtime with one thread. The CLI sends one request at a
/// time, so one thread is enough.
fn block_on<T>(future: impl Future<Output = Result<T, Error>>) -> Result<T, Error> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| {
            Error::new(
                Kind::Unexpected,
                format!("The CLI cannot start its async runtime ({error})."),
                "Report this problem to the Mothtrap CLI project.",
            )
        })?;
    runtime.block_on(future)
}
