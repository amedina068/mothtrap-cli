//! `mothtrap skills`: list, print, install, check and remove the agent
//! skills that the binary embeds (decisions D6 and D7 of docs/PLAN.md).
//!
//! The skills install only when a person runs `mothtrap skills install`.
//! `auth login` prints a hint. Nothing installs on its own.

pub mod install;
pub mod list;
pub mod read;
pub mod status;
pub mod uninstall;

use std::path::{Path, PathBuf};

use clap::{Args, ValueEnum};

use crate::error::Error;
use crate::skills::place::{self, Agent, Location, Scope};

/// The agents of `skills install` with no `--agent`: Claude Code reads
/// `.claude/skills`, and Codex, Cursor, Gemini CLI and most other agents read
/// `.agents/skills`.
pub const DEFAULT_AGENTS: [Agent; 2] = [Agent::Claude, Agent::Agents];

/// A value of `--agent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum AgentArg {
    /// .claude/skills, for Claude Code.
    Claude,
    /// .agents/skills, for Codex, Cursor, Gemini CLI and other agents. The alias is codex.
    #[value(alias = "codex")]
    Agents,
    /// .cursor/skills, for Cursor.
    Cursor,
    /// The three folders.
    All,
}

/// The target flags of `skills install` and `skills uninstall`.
#[derive(Debug, Clone, Default, Args)]
pub struct TargetArgs {
    /// Use the skill folders in the home folder, for example ~/.claude/skills. Without it, the CLI uses the project: the nearest folder with .git.
    #[arg(long)]
    pub global: bool,

    /// The agent folders, as a list: claude (.claude/skills), agents (.agents/skills, for Codex, Cursor, Gemini CLI and more), cursor (.cursor/skills) or all.
    #[arg(long, value_enum, value_delimiter = ',', value_name = "AGENT")]
    pub agent: Vec<AgentArg>,
}

impl TargetArgs {
    /// The skill folders of the flags. With no `--agent`, the agents are `default`.
    pub fn locations(&self, default: &[Agent]) -> Result<Vec<Location>, Error> {
        let mut agents: Vec<Agent> = Vec::new();
        for arg in &self.agent {
            match arg {
                AgentArg::Claude => agents.push(Agent::Claude),
                AgentArg::Agents => agents.push(Agent::Agents),
                AgentArg::Cursor => agents.push(Agent::Cursor),
                AgentArg::All => agents.extend(Agent::ALL),
            }
        }
        if agents.is_empty() {
            agents.extend_from_slice(default);
        }
        agents.sort();
        agents.dedup();
        let (scope, base) = if self.global {
            (Scope::Global, home()?)
        } else {
            (Scope::Project, project()?)
        };
        Ok(agents
            .into_iter()
            .map(|agent| Location::new(agent, scope, &base))
            .collect())
    }
}

/// The home folder, or the error with exit code 40.
pub fn home() -> Result<PathBuf, Error> {
    place::home_dir().ok_or_else(|| {
        Error::file(
            "no_home_folder",
            "The CLI cannot find the home folder. HOME and USERPROFILE are not set.",
            "Set HOME (or USERPROFILE on Windows), or install the skills in the project with no --global.",
        )
    })
}

/// The project folder: the nearest folder with `.git`, from the current
/// folder up.
pub fn project() -> Result<PathBuf, Error> {
    let cwd = std::env::current_dir().map_err(|error| {
        Error::file(
            "no_current_folder",
            format!("The CLI cannot read the current folder ({error})."),
            "Run the command in a folder that exists, or add --global.",
        )
    })?;
    Ok(place::project_root(&cwd))
}

/// The error of a file that the CLI cannot read, write or remove (exit 40).
pub fn file_error(path: &Path, verb: &str, error: &std::io::Error) -> Error {
    Error::file(
        "skill_file_error",
        format!("Cannot {verb} {} ({error}).", path.display()),
        "Check the path and its permissions.",
    )
}

/// The text of a path for the JSON data.
pub fn path_text(path: &Path) -> String {
    path.display().to_string()
}
