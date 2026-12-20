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
pub mod guard;
pub mod output;
pub mod registry;
pub mod skills;

use std::process::ExitCode;

use crate::cli::{
    AuthCommand, Command, DeploysCommand, EventsCommand, GlobalArgs, IssuesCommand, McpCommand, ProjectsCommand,
    ReleasesCommand, SkillsCommand, SourcemapsCommand,
};
use crate::commands::{Context, Reply};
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
            project: global.project,
        },
        output,
    };

    let (meta, result) = match command {
        Command::Auth { command } => match command {
            AuthCommand::Login(args) => (
                &commands::auth::login::META,
                block_on(commands::auth::login::run(args, &context)),
            ),
            AuthCommand::Status(args) => (
                &commands::auth::status::META,
                block_on(commands::auth::status::run(args, &context)),
            ),
            AuthCommand::Logout(args) => (
                &commands::auth::logout::META,
                commands::auth::logout::run(args, &context),
            ),
        },
        Command::Projects { command } => match command {
            ProjectsCommand::List(args) => (
                &commands::projects::list::META,
                block_on(commands::projects::list::run(args, &context)),
            ),
            ProjectsCommand::Show(args) => (
                &commands::projects::show::META,
                block_on(commands::projects::show::run(args, &context)),
            ),
        },
        Command::Issues { command } => match command {
            IssuesCommand::List(args) => (
                &commands::issues::list::META,
                block_on(commands::issues::list::run(args, &context)),
            ),
            IssuesCommand::Show(args) => (
                &commands::issues::show::META,
                block_on(commands::issues::show::run(args, &context)),
            ),
            IssuesCommand::Resolve(args) => (
                &commands::issues::resolve::META,
                block_on(commands::issues::resolve::run(args, &context)),
            ),
            IssuesCommand::Unresolve(args) => (
                &commands::issues::unresolve::META,
                block_on(commands::issues::unresolve::run(args, &context)),
            ),
            IssuesCommand::Mute(args) => (
                &commands::issues::mute::META,
                block_on(commands::issues::mute::run(args, &context)),
            ),
            IssuesCommand::Assign(args) => (
                &commands::issues::assign::META,
                block_on(commands::issues::assign::run(args, &context)),
            ),
            IssuesCommand::Comment(args) => (
                &commands::issues::comment::META,
                block_on(commands::issues::comment::run(args, &context)),
            ),
            IssuesCommand::Comments(args) => (
                &commands::issues::comments::META,
                block_on(commands::issues::comments::run(args, &context)),
            ),
        },
        Command::Events { command } => match command {
            EventsCommand::List(args) => (
                &commands::events::list::META,
                block_on(commands::events::list::run(args, &context)),
            ),
            EventsCommand::Show(args) => (
                &commands::events::show::META,
                block_on(commands::events::show::run(args, &context)),
            ),
        },
        Command::Releases { command } => match command {
            ReleasesCommand::List(args) => (
                &commands::releases::list::META,
                block_on(commands::releases::list::run(args, &context)),
            ),
        },
        Command::Sourcemaps { command } => match command {
            SourcemapsCommand::Upload(args) => (
                &commands::sourcemaps::upload::META,
                block_on(commands::sourcemaps::upload::run(args, &context)),
            ),
            SourcemapsCommand::List(args) => (
                &commands::sourcemaps::list::META,
                block_on(commands::sourcemaps::list::run(args, &context)),
            ),
        },
        Command::Deploys { command } => match command {
            DeploysCommand::New(args) => (
                &commands::deploys::new::META,
                block_on(commands::deploys::new::run(args, &context)),
            ),
        },
        Command::Skills { command } => match command {
            SkillsCommand::List(args) => (&commands::skills::list::META, commands::skills::list::run(args)),
            SkillsCommand::Read(args) => (&commands::skills::read::META, commands::skills::read::run(args)),
            SkillsCommand::Install(args) => (&commands::skills::install::META, commands::skills::install::run(args)),
            SkillsCommand::Status(args) => (&commands::skills::status::META, commands::skills::status::run(args)),
            SkillsCommand::Uninstall(args) => (
                &commands::skills::uninstall::META,
                commands::skills::uninstall::run(args),
            ),
        },
        Command::Mcp { command } => match command {
            McpCommand::Connect(args) => (
                &commands::mcp::connect::META,
                commands::mcp::connect::run(args, &context),
            ),
        },
        Command::Doctor(args) => (&commands::doctor::META, block_on(commands::doctor::run(args, &context))),
        Command::Api(args) => (
            &commands::api::META,
            block_on(commands::api::run(args, &context)).map(Reply::Data),
        ),
        Command::Commands(args) => (&commands::describe::META, commands::describe::run(args)),
        Command::Completion(args) => (&commands::completion::META, commands::completion::run(args)),
    };

    let name = meta.command();
    match result {
        Ok(reply) => {
            let code = reply.exit_code();
            context.output.reply(&name, reply);
            ExitCode::from(code)
        }
        Err(error) => {
            context.output.failure(&name, &error);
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
