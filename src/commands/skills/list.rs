//! `mothtrap skills list`: the skills that the binary embeds, with their
//! versions and files. It writes nothing.

use clap::Args;
use serde_json::{Value, json};

use crate::commands::Reply;
use crate::error::{Error, Kind};
use crate::registry::Meta;
use crate::skills;

/// The registry entry of `mothtrap skills list`.
pub const META: Meta = Meta {
    path: &["skills", "list"],
    examples: &["mothtrap skills list", "mothtrap skills list --json"],
    endpoint: None,
    ability: None,
    data: "{version, items[{name, description, version, files[]}]}",
    exit_codes: &[Kind::Usage],
    writes: false,
    needs_person: false,
};

/// The arguments of `mothtrap skills list`. The command has no flags of its own.
#[derive(Debug, Clone, Default, Args)]
pub struct ListArgs {}

/// Runs the command. The data is `{version, items}`.
pub fn run(_args: &ListArgs) -> Result<Reply, Error> {
    let items: Vec<Value> = skills::embedded()
        .iter()
        .map(|skill| {
            json!({
                "name": skill.name,
                "description": skill.description,
                "version": skill.version,
                "files": skill.files.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(),
            })
        })
        .collect();
    let data = json!({ "version": skills::VERSION, "items": items });
    let text = text(&data);
    Ok(Reply::Text { data, text })
}

fn text(data: &Value) -> String {
    let mut lines = Vec::new();
    for item in data["items"].as_array().map(Vec::as_slice).unwrap_or_default() {
        lines.push(format!(
            "{} {}",
            item["name"].as_str().unwrap_or_default(),
            item["version"].as_str().unwrap_or_default()
        ));
        lines.push(format!("  {}", item["description"].as_str().unwrap_or_default()));
    }
    lines.push(String::new());
    lines.push("Run mothtrap skills read <NAME> to print a skill.".to_owned());
    lines.push("Run mothtrap skills install to write the skills to the agent folders.".to_owned());
    lines.join("\n")
}
