//! `mothtrap mcp connect [--client <CLIENT>] [--write]`: print or apply the
//! MCP config of Claude Code, Codex or Cursor.
//!
//! - Without `--write`, the command prints the lines of the server command
//!   `mcp:connect` for the URL of the CLI. It calls no server and needs no
//!   token.
//! - With `--write`, it runs `claude mcp add`, or it changes
//!   `~/.codex/config.toml` and `~/.cursor/mcp.json` (see [`super::write`]).
//! - The URL comes from the flag, the env, `.mothtrap.json` or the user
//!   config file. With no URL, the command exits 10.

use std::path::{Path, PathBuf};

use clap::Args;
use serde_json::{Value, json};

use super::lines::{Client, Instance, TOKEN_ENV};
use super::write::{self, Change, Written};
use crate::commands::{Context, Reply};
use crate::error::{Error, Kind, visible};
use crate::guard::CONTAINER_ENV;
use crate::registry::Meta;
use crate::skills::place;

/// The registry entry of `mothtrap mcp connect`.
pub const META: Meta = Meta {
    path: &["mcp", "connect"],
    examples: &[
        "mothtrap mcp connect --client claude",
        "mothtrap mcp connect --client cursor --write",
        "mothtrap mcp connect --client all --write",
    ],
    endpoint: None,
    ability: None,
    data: "{client, lines[], written[{client, target, change, backup}]}",
    exit_codes: &[Kind::Usage, Kind::NoCredentials, Kind::LocalFile],
    writes: true,
    needs_person: false,
};

/// The arguments of `mothtrap mcp connect`.
#[derive(Debug, Clone, Args)]
#[expect(
    clippy::doc_markdown,
    reason = "The doc comments are the help text, and the terminal shows backticks as they are."
)]
pub struct ConnectArgs {
    /// The MCP client: claude (Claude Code), codex, cursor, json (a generic mcpServers object) or all (claude, codex and cursor).
    #[arg(long, value_enum, default_value = "claude", value_name = "CLIENT")]
    pub client: Client,

    /// Apply the config: run claude mcp add, or change ~/.codex/config.toml and ~/.cursor/mcp.json after a backup. The files hold only the name MOTHTRAP_TOKEN, never the token.
    #[arg(long)]
    pub write: bool,
}

/// Runs the command. The data is `{client, lines, written}`.
pub fn run(args: &ConnectArgs, context: &Context) -> Result<Reply, Error> {
    let targets: &[Client] = match (args.write, args.client) {
        (false, _) => &[],
        (true, Client::Json) => {
            return Err(Error::usage(
                "no_write_target",
                "--write does not take --client json. The json client has no config file.",
                "Add --client claude, codex, cursor or all, or remove --write and copy the lines.",
            ));
        }
        (true, Client::All) => &[Client::Claude, Client::Codex, Client::Cursor],
        (true, client) => match client {
            Client::Claude => &[Client::Claude],
            Client::Codex => &[Client::Codex],
            _ => &[Client::Cursor],
        },
    };

    let settings = context.settings()?;
    let url = settings.require_url()?;
    let container = std::env::var(CONTAINER_ENV).ok();
    let instance = Instance::new(url, container.as_deref());
    let lines = instance.lines(args.client);

    let mut written = Vec::new();
    let mut errors = Vec::new();
    if !targets.is_empty() {
        // The agent sends its token to this URL, so the person sees it first.
        if let Some(file) = settings.unconfirmed_file() {
            context.output.messages().warn(&format!(
                "The config gets the URL {} from {}. A repo can change this file. If this is not your instance, remove the entry mothtrap from the config.",
                visible(url),
                visible(&file.display().to_string())
            ));
        }
        let home = home()?;
        for target in targets {
            let result = match target {
                Client::Claude => write::claude(&instance),
                Client::Codex => write::codex(&codex_path(&home), &instance),
                _ => write::cursor(&cursor_path(&home), &instance),
            };
            match result {
                Ok(item) => written.push(item),
                Err(error) => errors.push(error),
            }
        }
    }

    let data = json!({
        "client": args.client.name(),
        "lines": lines,
        "written": written.iter().map(Written::to_json).collect::<Vec<Value>>(),
    });
    let text = if args.write {
        write_text(&written)
    } else {
        lines.join("\n")
    };
    if errors.is_empty() {
        Ok(Reply::Text { data, text })
    } else {
        Ok(Reply::Partial { data, text, errors })
    }
}

/// `~/.codex/config.toml`.
pub fn codex_path(home: &Path) -> PathBuf {
    home.join(".codex").join("config.toml")
}

/// `~/.cursor/mcp.json`.
pub fn cursor_path(home: &Path) -> PathBuf {
    home.join(".cursor").join("mcp.json")
}

/// The home folder, or the error with exit code 40.
fn home() -> Result<PathBuf, Error> {
    place::home_dir().ok_or_else(|| {
        Error::file(
            "no_home_folder",
            "The CLI cannot find the home folder. HOME and USERPROFILE are not set.",
            "Set HOME (or USERPROFILE on Windows), or remove --write and copy the lines.",
        )
    })
}

/// The text of `--write`: one line for each client.
fn write_text(written: &[Written]) -> String {
    let mut lines: Vec<String> = written
        .iter()
        .map(|item| match (item.client, item.change) {
            ("claude", Change::Added) => "Added the MCP server mothtrap to Claude Code with claude mcp add.".to_owned(),
            ("claude", _) => {
                "Claude Code already has an MCP server with the name mothtrap. Nothing changed.".to_owned()
            }
            (_, Change::Created) => format!("Created {}.", item.target),
            (_, Change::Updated) => match &item.backup {
                Some(backup) => format!("Updated {}. The backup is {}.", item.target, backup.display()),
                None => format!("Updated {}.", item.target),
            },
            (_, _) => format!("{} already has the MCP server mothtrap. Nothing changed.", item.target),
        })
        .collect();
    if written.iter().any(|item| item.change != Change::Unchanged) {
        lines.push(format!(
            "The config holds only the name {TOKEN_ENV}. Set {TOKEN_ENV} in the env of the agent, then start a new agent session."
        ));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_write_text_names_each_change() {
        let items = [
            Written {
                client: "claude",
                target: "claude mcp add".to_owned(),
                change: Change::Unchanged,
                backup: None,
            },
            Written {
                client: "cursor",
                target: "/h/.cursor/mcp.json".to_owned(),
                change: Change::Updated,
                backup: Some(PathBuf::from("/h/.cursor/mcp.json.bak.1")),
            },
        ];
        assert_eq!(
            write_text(&items),
            "Claude Code already has an MCP server with the name mothtrap. Nothing changed.\n\
             Updated /h/.cursor/mcp.json. The backup is /h/.cursor/mcp.json.bak.1.\n\
             The config holds only the name MOTHTRAP_TOKEN. Set MOTHTRAP_TOKEN in the env of the agent, then start a new agent session."
        );
    }

    #[test]
    fn an_unchanged_run_has_no_token_reminder() {
        let item = Written {
            client: "codex",
            target: "/h/.codex/config.toml".to_owned(),
            change: Change::Unchanged,
            backup: None,
        };
        assert_eq!(
            write_text(&[item]),
            "/h/.codex/config.toml already has the MCP server mothtrap. Nothing changed."
        );
    }
}
