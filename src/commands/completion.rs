//! `mothtrap completion <SHELL>`: prints the shell completion script. The
//! script goes to stdout as it is, also when stdout is not a terminal.

use clap::{Args, ValueEnum};
use clap_complete::Shell;

use super::Reply;
use crate::error::{Error, Kind};
use crate::registry::{self, Meta};

/// The registry entry of `mothtrap completion`.
pub const META: Meta = Meta {
    path: &["completion"],
    examples: &[
        "mothtrap completion bash > ~/.local/share/bash-completion/completions/mothtrap",
        "mothtrap completion zsh > \"${fpath[1]}/_mothtrap\"",
        "mothtrap completion fish > ~/.config/fish/completions/mothtrap.fish",
        "mothtrap completion powershell >> $PROFILE",
    ],
    endpoint: None,
    ability: None,
    data: "text only: the completion script, also when stdout is not a terminal",
    exit_codes: &[Kind::Usage],
    writes: false,
    needs_person: false,
};

/// The shells that `mothtrap completion` supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CompletionShell {
    Bash,
    Zsh,
    Fish,
    Powershell,
}

impl From<CompletionShell> for Shell {
    fn from(shell: CompletionShell) -> Self {
        match shell {
            CompletionShell::Bash => Self::Bash,
            CompletionShell::Zsh => Self::Zsh,
            CompletionShell::Fish => Self::Fish,
            CompletionShell::Powershell => Self::PowerShell,
        }
    }
}

/// The arguments of `mothtrap completion`.
#[derive(Debug, Clone, Args)]
pub struct CompletionArgs {
    /// The shell.
    #[arg(value_name = "SHELL", value_enum)]
    pub shell: CompletionShell,
}

/// Runs the command and returns the script.
pub fn run(args: &CompletionArgs) -> Result<Reply, Error> {
    let mut script = Vec::new();
    clap_complete::generate(
        Shell::from(args.shell),
        &mut registry::command(),
        "mothtrap",
        &mut script,
    );
    String::from_utf8(script).map(Reply::Raw).map_err(|error| {
        Error::new(
            Kind::Unexpected,
            format!("The completion script is not UTF-8 ({error})."),
            "Report this problem to the Mothtrap CLI project.",
        )
    })
}
