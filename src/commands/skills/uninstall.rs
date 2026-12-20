//! `mothtrap skills uninstall [--global] [--agent <AGENT>]`: remove the skill
//! files that the CLI wrote. A file that a person changed, and a file with no
//! marker, stay. With no `--agent`, the command uses the three agent folders.

use std::fs;

use clap::Args;
use serde_json::{Value, json};

use super::{TargetArgs, file_error, path_text};
use crate::commands::Reply;
use crate::error::{Error, Kind};
use crate::registry::Meta;
use crate::skills;
use crate::skills::place::{self, Agent, State};

/// The registry entry of `mothtrap skills uninstall`.
pub const META: Meta = Meta {
    path: &["skills", "uninstall"],
    examples: &[
        "mothtrap skills uninstall",
        "mothtrap skills uninstall --global --agent claude",
    ],
    endpoint: None,
    ability: None,
    data: "{items[{path, skill, file, agent, scope, state}]}",
    exit_codes: &[Kind::Usage, Kind::LocalFile],
    writes: true,
    needs_person: false,
};

/// The arguments of `mothtrap skills uninstall`.
#[derive(Debug, Clone, Default, Args)]
pub struct UninstallArgs {
    #[command(flatten)]
    pub target: TargetArgs,
}

/// Runs the command. The data is `{items}`. The state of an item is
/// `removed`, or `modified` or `unmanaged` for a file that stays.
pub fn run(args: &UninstallArgs) -> Result<Reply, Error> {
    let skills = skills::embedded();
    let mut items = Vec::new();
    for location in args.target.locations(&Agent::ALL)? {
        let entries = place::scan(&location, &skills).map_err(|error| file_error(&location.dir, "read", &error))?;
        for entry in entries {
            if entry.state == State::Missing {
                continue;
            }
            let state = if entry.state.is_ours() {
                fs::remove_file(&entry.path).map_err(|error| file_error(&entry.path, "remove", &error))?;
                if let Some(parent) = entry.path.parent() {
                    place::remove_empty_dirs(parent, &location.dir);
                }
                "removed"
            } else {
                entry.state.name()
            };
            items.push(json!({
                "path": path_text(&entry.path),
                "skill": entry.skill,
                "file": entry.file,
                "agent": location.agent.name(),
                "scope": location.scope.name(),
                "state": state,
            }));
        }
    }
    let data = json!({ "items": items });
    let text = text(&data);
    Ok(Reply::Text { data, text })
}

fn text(data: &Value) -> String {
    let items = data["items"].as_array().map(Vec::as_slice).unwrap_or_default();
    let removed = items.iter().filter(|item| item["state"] == "removed").count();
    let kept: Vec<&Value> = items.iter().filter(|item| item["state"] != "removed").collect();
    if items.is_empty() {
        return "No skill files of the CLI in these folders. Nothing changed.".to_owned();
    }
    let mut lines = vec![format!("Removed {removed} skill files.")];
    for item in kept {
        lines.push(format!(
            "kept  {} ({}). A person changed it or wrote it.",
            item["path"].as_str().unwrap_or_default(),
            item["state"].as_str().unwrap_or_default()
        ));
    }
    lines.join("\n")
}
