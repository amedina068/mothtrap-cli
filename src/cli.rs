//! The clap tree of the CLI.

use clap::{ArgAction, Args, Parser, Subcommand};

use crate::commands::api::ApiArgs;
use crate::commands::auth::login::LoginArgs;
use crate::commands::auth::logout::LogoutArgs;
use crate::commands::auth::status::StatusArgs;
use crate::commands::completion::CompletionArgs;
use crate::commands::deploys::new::NewArgs as DeploysNewArgs;
use crate::commands::describe::CommandsArgs;
use crate::commands::doctor::DoctorArgs;
use crate::commands::events::list::ListArgs as EventsListArgs;
use crate::commands::events::show::ShowArgs as EventsShowArgs;
use crate::commands::issues::assign::AssignArgs;
use crate::commands::issues::comment::CommentArgs;
use crate::commands::issues::comments::CommentsArgs;
use crate::commands::issues::list::ListArgs as IssuesListArgs;
use crate::commands::issues::mute::MuteArgs;
use crate::commands::issues::resolve::ResolveArgs;
use crate::commands::issues::show::ShowArgs as IssuesShowArgs;
use crate::commands::issues::unresolve::UnresolveArgs;
use crate::commands::mcp::connect::ConnectArgs;
use crate::commands::projects::list::ListArgs;
use crate::commands::projects::show::ShowArgs;
use crate::commands::releases::list::ListArgs as ReleasesListArgs;
use crate::commands::skills::install::InstallArgs;
use crate::commands::skills::list::ListArgs as SkillsListArgs;
use crate::commands::skills::read::ReadArgs;
use crate::commands::skills::status::StatusArgs as SkillsStatusArgs;
use crate::commands::skills::uninstall::UninstallArgs;
use crate::commands::sourcemaps::list::ListArgs as SourcemapsListArgs;
use crate::commands::sourcemaps::upload::UploadArgs;
use crate::config::Secret;

// The binary handles the version flag. Clap does not print it, because all
// stdout goes through the output module.

/// The client CLI of Mothtrap, the self-hosted error tracker.
#[derive(Debug, Parser)]
#[command(
    name = "mothtrap",
    disable_version_flag = true,
    arg_required_else_help = true,
    after_help = "\
Examples:
  mothtrap commands --json
  mothtrap projects list
  mothtrap issues list --project shop
  mothtrap api GET /projects
  MOTHTRAP_URL=https://errors.example.com mothtrap api GET /projects/1/issues --paginate"
)]
pub struct Cli {
    /// Print the version.
    #[arg(short = 'V', long, action = ArgAction::SetTrue)]
    pub version: bool,

    #[command(flatten)]
    pub global: GlobalArgs,

    #[command(subcommand)]
    pub command: Option<Command>,
}

/// The part of `--help` with the flags that each command has.
const GLOBAL_HEADING: &str = "Global options";

/// The flags of every command (section 3.1 of docs/PLAN.md).
#[derive(Debug, Clone, Default, Args)]
#[expect(clippy::struct_excessive_bools, reason = "Each bool is one clap flag.")]
#[expect(
    clippy::doc_markdown,
    reason = "The doc comments are the help text, and the terminal shows backticks as they are."
)]
pub struct GlobalArgs {
    /// The URL of the Mothtrap instance. Env: MOTHTRAP_URL.
    #[arg(long, global = true, help_heading = GLOBAL_HEADING, value_name = "URL")]
    pub url: Option<String>,

    /// The API token. Env: MOTHTRAP_TOKEN. Prefer the env, because other users can see a flag in the process list.
    #[arg(long, global = true, help_heading = GLOBAL_HEADING, value_name = "TOKEN")]
    pub token: Option<Secret>,

    /// The id, the slug, or org-slug/project-slug of the project. Env: MOTHTRAP_PROJECT. Without it, the CLI reads "project" in .mothtrap.json.
    #[arg(long, global = true, help_heading = GLOBAL_HEADING, value_name = "ID|SLUG")]
    pub project: Option<String>,

    /// Write one JSON envelope to stdout. This is the default when stdout is not a terminal.
    #[arg(long, global = true, help_heading = GLOBAL_HEADING)]
    pub json: bool,

    /// Never ask a question. The CLI also never asks when stdin is not a terminal or CI=true.
    #[arg(long, global = true, help_heading = GLOBAL_HEADING)]
    pub no_input: bool,

    /// Keep only these fields of each record, for example --fields id,title.
    #[arg(long, global = true, help_heading = GLOBAL_HEADING, value_name = "FIELDS", value_delimiter = ',')]
    pub fields: Vec<String>,

    /// Write no messages and no warnings to stderr. Errors still show.
    #[arg(long, global = true, help_heading = GLOBAL_HEADING, conflicts_with = "verbose")]
    pub quiet: bool,

    /// Write each request and answer status to stderr. The token never shows.
    #[arg(long, global = true, help_heading = GLOBAL_HEADING)]
    pub verbose: bool,
}

/// The commands. Each command also has a `META` entry in
/// `crate::registry::REGISTRY`. A test fails when one of them is missing.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Store, show and remove the API token of an instance.
    Auth {
        #[command(subcommand)]
        command: AuthCommand,
    },

    /// List the projects, or show one project.
    Projects {
        #[command(subcommand)]
        command: ProjectsCommand,
    },

    /// List, show and change the issues of a project, and read and write their comments.
    Issues {
        #[command(subcommand)]
        command: IssuesCommand,
    },

    /// List the events of an issue, or show one event with its stack trace and code locations.
    Events {
        #[command(subcommand)]
        command: EventsCommand,
    },

    /// List the releases of a project.
    Releases {
        #[command(subcommand)]
        command: ReleasesCommand,
    },

    /// Upload the source maps of a release from CI, or list the stored maps of a release.
    Sourcemaps {
        #[command(subcommand)]
        command: SourcemapsCommand,
    },

    /// Record a deploy of a release from CI, with the commit and the repository from git.
    Deploys {
        #[command(subcommand)]
        command: DeploysCommand,
    },

    /// List, print and install the agent skills for Claude Code, Codex and Cursor. The binary embeds them.
    Skills {
        #[command(subcommand)]
        command: SkillsCommand,
    },

    /// Print or apply the MCP config that connects Claude Code, Codex or Cursor to the MCP server of the instance.
    Mcp {
        #[command(subcommand)]
        command: McpCommand,
    },

    /// Check the URL, the server, the token, the abilities, the project, the clock and the agent skills of this computer.
    Doctor(DoctorArgs),

    /// Call any /api/v1 route with the token. The data is the answer body.
    Api(ApiArgs),

    /// Describe each command: the arguments, the flags, the examples, the API route, the ability and the exit codes.
    Commands(CommandsArgs),

    /// Print the shell completion script for bash, zsh, fish or PowerShell.
    Completion(CompletionArgs),
}

/// The commands of `mothtrap auth`.
#[derive(Debug, Subcommand)]
pub enum AuthCommand {
    /// Log in with the browser (device login) or an API token, then store the URL and the token in the user config file.
    Login(LoginArgs),

    /// Show the URL, the masked token, the project, the source of each setting, and the user of the token.
    Status(StatusArgs),

    /// Remove the stored token of the URL from the user config file.
    Logout(LogoutArgs),
}

/// The commands of `mothtrap projects`.
#[derive(Debug, Subcommand)]
pub enum ProjectsCommand {
    /// List the projects that the token can see, one page at a time or all of them.
    List(ListArgs),

    /// Show one project by id or slug, with its connection values and masked keys.
    Show(ShowArgs),
}

/// The commands of `mothtrap issues`.
#[derive(Debug, Subcommand)]
pub enum IssuesCommand {
    /// List the issues of the project, with the filters of the dashboard.
    List(IssuesListArgs),

    /// Show one or more issues by id or short id, with the latest event, the stack trace and the code locations.
    Show(IssuesShowArgs),

    /// Resolve one or more issues now, in a release, or in the next release.
    Resolve(ResolveArgs),

    /// Set one or more resolved or muted issues back to unresolved.
    Unresolve(UnresolveArgs),

    /// Mute one or more issues until an unresolve, until a time, or for a duration.
    Mute(MuteArgs),

    /// Set or remove the assignee of one or more issues.
    Assign(AssignArgs),

    /// Add a comment to an issue as the user of the token. Each call adds a new comment.
    Comment(CommentArgs),

    /// List the comments of an issue, oldest first.
    Comments(CommentsArgs),
}

/// The commands of `mothtrap events`.
#[derive(Debug, Subcommand)]
pub enum EventsCommand {
    /// List the stored events of an issue, newest first.
    List(EventsListArgs),

    /// Show one event of the project by its id, with its issue, the stack trace and the code locations.
    Show(EventsShowArgs),
}

/// The commands of `mothtrap releases`.
#[derive(Debug, Subcommand)]
pub enum ReleasesCommand {
    /// List the releases of the project, newest first, with their counts of events and new issues.
    List(ReleasesListArgs),
}

/// The commands of `mothtrap sourcemaps`.
#[derive(Debug, Subcommand)]
pub enum SourcemapsCommand {
    /// Check the source maps on this computer, then upload them to a release in groups of 20 files and 48 MiB.
    Upload(UploadArgs),

    /// List the stored source maps of a release.
    List(SourcemapsListArgs),
}

/// The commands of `mothtrap deploys`.
#[derive(Debug, Subcommand)]
pub enum DeploysCommand {
    /// Record a deploy of a release to an environment. A retry with the same --id records no second deploy.
    New(DeploysNewArgs),
}

/// The commands of `mothtrap skills`.
#[derive(Debug, Subcommand)]
pub enum SkillsCommand {
    /// List the agent skills that this binary embeds, with their versions and files.
    List(SkillsListArgs),

    /// Print one file of an embedded skill with no install, so an agent can read it.
    Read(ReadArgs),

    /// Write the skills to the agent folders of the project, or of the home folder with --global. The default agents are claude and agents.
    Install(InstallArgs),

    /// Compare the installed skills with this version in each agent folder of the project and of the home folder.
    Status(SkillsStatusArgs),

    /// Remove the skill files that the CLI wrote. Files that a person changed stay. The default agents are all three.
    Uninstall(UninstallArgs),
}

/// The commands of `mothtrap mcp`.
#[derive(Debug, Subcommand)]
#[expect(
    clippy::doc_markdown,
    reason = "The doc comments are the help text, and the terminal shows backticks as they are."
)]
pub enum McpCommand {
    /// Print the MCP config of Claude Code, Codex or Cursor for the instance, or apply it with --write. The token stays in MOTHTRAP_TOKEN.
    Connect(ConnectArgs),
}
