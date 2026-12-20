//! `mothtrap skills install [--global] [--agent <AGENT>] [--force] [--dry-run]`:
//! write the embedded skills to the agent folders (decision D6: only on
//! request).
//!
//! - Each file goes to a temp file in the same folder, then a rename puts it
//!   in place.
//! - The CLI replaces a file only when its marker is intact: the CLI wrote
//!   it, and nobody changed it. A file that a person changed, or a file with
//!   no marker, stays. `--force` replaces it. Such a file gives exit 3.
//! - An old file of the CLI that this version does not have goes away.

use std::fs;

use clap::Args;
use serde_json::{Value, json};

use super::{DEFAULT_AGENTS, TargetArgs, file_error, path_text};
use crate::commands::Reply;
use crate::error::{Error, Kind};
use crate::registry::Meta;
use crate::skills::place::{self, Entry, State};
use crate::skills::{self, VERSION};

/// The registry entry of `mothtrap skills install`.
pub const META: Meta = Meta {
    path: &["skills", "install"],
    examples: &[
        "mothtrap skills install",
        "mothtrap skills install --global --agent all",
        "mothtrap skills install --agent claude --dry-run",
    ],
    endpoint: None,
    ability: None,
    data: "{dry_run, written[{path}], skipped[{path, reason}], removed[{path}]}",
    exit_codes: &[Kind::Usage, Kind::Conflict, Kind::LocalFile],
    writes: true,
    needs_person: false,
};

/// The arguments of `mothtrap skills install`.
#[derive(Debug, Clone, Default, Args)]
pub struct InstallArgs {
    #[command(flatten)]
    pub target: TargetArgs,

    /// Also replace the skill files that a person changed, and the files with no mothtrap-cli marker.
    #[arg(long)]
    pub force: bool,

    /// List the files that the command writes and removes. Write nothing.
    #[arg(long)]
    pub dry_run: bool,
}

/// Runs the command. The data is `{dry_run, written, skipped, removed}`.
pub fn run(args: &InstallArgs) -> Result<Reply, Error> {
    let skills = skills::embedded();
    let locations = args.target.locations(&DEFAULT_AGENTS)?;
    let mut written = Vec::new();
    let mut skipped = Vec::new();
    let mut removed = Vec::new();
    let mut errors = Vec::new();
    for location in &locations {
        let entries = place::scan(location, &skills).map_err(|error| file_error(&location.dir, "read", &error))?;
        for entry in entries {
            let path = path_text(&entry.path);
            match (entry.state, entry.content) {
                (State::Current, _) => skipped.push(json!({"path": path, "reason": "current"})),
                (State::Orphaned, _) => {
                    if !args.dry_run {
                        fs::remove_file(&entry.path).map_err(|error| file_error(&entry.path, "remove", &error))?;
                        if let Some(parent) = entry.path.parent() {
                            place::remove_empty_dirs(parent, &location.dir);
                        }
                    }
                    removed.push(json!({"path": path}));
                }
                (State::Modified | State::Unmanaged, _) if !args.force => {
                    skipped.push(json!({"path": path, "reason": entry.state.name()}));
                    errors.push(conflict(&entry));
                }
                (_, Some(content)) => {
                    if !args.dry_run {
                        place::write_atomic(&entry.path, content.as_bytes())
                            .map_err(|error| file_error(&entry.path, "write", &error))?;
                    }
                    written.push(json!({"path": path}));
                }
                // Only an orphaned file has no embedded text.
                (_, None) => {}
            }
        }
    }

    let data = json!({
        "dry_run": args.dry_run,
        "written": written,
        "skipped": skipped,
        "removed": removed,
    });
    let dirs: Vec<String> = locations.iter().map(|location| path_text(&location.dir)).collect();
    let text = text(&data, &dirs);
    if errors.is_empty() {
        Ok(Reply::Text { data, text })
    } else {
        Ok(Reply::Partial { data, text, errors })
    }
}

/// The error of a file that the CLI keeps (exit 3).
fn conflict(entry: &Entry) -> Error {
    let message = match entry.state {
        State::Modified => format!(
            "A person changed {} after the CLI wrote it. The CLI keeps the file.",
            entry.path.display()
        ),
        _ => format!(
            "{} has no mothtrap-cli marker. The CLI keeps the file.",
            entry.path.display()
        ),
    };
    Error::new(
        Kind::Conflict,
        message,
        "Keep the file, or add --force to replace it with the skill of this version.",
    )
    .with_code("skill_file_changed")
}

fn text(data: &Value, dirs: &[String]) -> String {
    let list = |key: &str| data[key].as_array().map(Vec::as_slice).unwrap_or_default();
    let path = |item: &Value| item["path"].as_str().unwrap_or_default().to_owned();
    let current = list("skipped")
        .iter()
        .filter(|item| item["reason"] == "current")
        .count();
    let kept: Vec<&Value> = list("skipped")
        .iter()
        .filter(|item| item["reason"] != "current")
        .collect();
    let mut lines = Vec::new();
    if data["dry_run"] == true {
        lines.push(format!(
            "Dry run of the skills of mothtrap-cli {VERSION}. Nothing changed."
        ));
        lines.extend(list("written").iter().map(|item| format!("write   {}", path(item))));
        lines.extend(list("removed").iter().map(|item| format!("remove  {}", path(item))));
    } else {
        lines.push(format!(
            "Installed the skills of mothtrap-cli {VERSION} in {}.",
            dirs.join(" and ")
        ));
        lines.push(format!(
            "{} files written, {current} files current, {} old files removed.",
            list("written").len(),
            list("removed").len()
        ));
    }
    for item in kept {
        lines.push(format!(
            "kept    {} ({}). Add --force to replace it.",
            path(item),
            item["reason"].as_str().unwrap_or_default()
        ));
    }
    if data["dry_run"] != true && !list("written").is_empty() {
        lines.push("Start a new agent session to load the skills.".to_owned());
    }
    lines.join("\n")
}
