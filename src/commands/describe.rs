//! `mothtrap commands [NAME]`: describes each command from the registry, so an
//! agent learns the CLI in one call.

use clap::Args;
use serde_json::Value;

use super::Reply;
use crate::error::{Error, Kind};
use crate::registry::{self, Meta};

/// The registry entry of `mothtrap commands`.
pub const META: Meta = Meta {
    path: &["commands"],
    examples: &[
        "mothtrap commands",
        "mothtrap commands --json",
        "mothtrap commands api --json",
    ],
    endpoint: None,
    ability: None,
    data: "{version, global_flags[], exit_codes[], commands[]}, or one command when NAME is given",
    exit_codes: &[Kind::Usage],
    writes: false,
    needs_person: false,
};

/// The arguments of `mothtrap commands`.
#[derive(Debug, Clone, Args)]
pub struct CommandsArgs {
    /// Show only this command, for example api or issues list.
    #[arg(value_name = "NAME")]
    pub name: Vec<String>,
}

/// Runs the command. The text for a person is a short table, or the details
/// of one command.
pub fn run(args: &CommandsArgs) -> Result<Reply, Error> {
    if args.name.is_empty() {
        let data = registry::describe_all();
        let text = table(&data);
        return Ok(Reply::Text { data, text });
    }
    let meta = lookup(&args.name)?;
    let data = registry::describe(meta);
    let text = details(&data);
    Ok(Reply::Text { data, text })
}

/// Finds a command by its words (`issues list`), by a dotted name
/// (`issues.list`) or by its envelope name (`client.issues.list`).
fn lookup(words: &[String]) -> Result<&'static Meta, Error> {
    let joined = words.join(" ");
    let name = joined.strip_prefix("client.").unwrap_or(&joined).replace('.', " ");
    let path: Vec<&str> = name.split_whitespace().collect();
    registry::find(&path).ok_or_else(|| {
        Error::usage(
            "unknown_command",
            format!("The client CLI has no command {name}."),
            "Run mothtrap commands to see each command.",
        )
        .with_next("mothtrap commands")
    })
}

/// The short table of all the commands.
fn table(data: &Value) -> String {
    let rows: Vec<(String, &str, &str)> = items(&data["commands"])
        .iter()
        .map(|command| {
            (
                text(&command["name"]).to_owned(),
                if command["writes"] == true { "yes" } else { "no" },
                text(&command["summary"]),
            )
        })
        .collect();
    let width = rows
        .iter()
        .map(|(name, _, _)| name.len())
        .chain(["COMMAND".len()])
        .max()
        .unwrap_or_default();
    let mut lines = vec![format!("{:width$}  WRITES  SUMMARY", "COMMAND")];
    for (name, writes, summary) in rows {
        lines.push(format!("{name:width$}  {writes:6}  {summary}"));
    }
    lines.push(String::new());
    lines.push("Run mothtrap commands <NAME> for the details of one command.".to_owned());
    lines.push("Run mothtrap commands --json for all the details as JSON.".to_owned());
    lines.join("\n")
}

/// The details of one command.
fn details(command: &Value) -> String {
    let list = |value: &Value| {
        let names: Vec<String> = items(value)
            .iter()
            .map(|item| match item {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            })
            .collect();
        names.join(", ")
    };
    let mut lines = vec![
        format!("mothtrap {}", text(&command["name"])),
        format!("  {}", text(&command["summary"])),
        String::new(),
        format!("Usage: {}", text(&command["usage"])),
        format!("Endpoint: {}", or_none(&command["endpoint"])),
        format!("Ability: {}", or_none(&command["ability"])),
        format!("Data: {}", text(&command["data"])),
        format!("Writes: {}", yes_no(&command["writes"])),
        format!("Needs a person: {}", yes_no(&command["needs_person"])),
        format!("Exit codes: {}", list(&command["exit_codes"])),
    ];
    let arguments = items(&command["arguments"]);
    let flags = items(&command["flags"]);
    if !arguments.is_empty() || !flags.is_empty() {
        lines.push(String::new());
        lines.push("Arguments and flags:".to_owned());
        for argument in arguments {
            lines.push(format!("  {:16}  {}", text(&argument["name"]), text(&argument["help"])));
        }
        for flag in flags {
            lines.push(format!("  {:16}  {}", text(&flag["name"]), text(&flag["help"])));
        }
    }
    lines.push(String::new());
    lines.push("Examples:".to_owned());
    for example in items(&command["examples"]) {
        lines.push(format!("  {}", text(example)));
    }
    lines.join("\n")
}

fn items(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn or_none(value: &Value) -> &str {
    value.as_str().unwrap_or("none")
}

fn yes_no(value: &Value) -> &'static str {
    if *value == true { "yes" } else { "no" }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn the_table_has_one_row_for_each_command() {
        let text = table(&registry::describe_all());

        insta::assert_snapshot!(text);
    }

    #[test]
    fn the_details_show_the_usage_and_the_examples() {
        let text = details(&registry::describe(&crate::commands::api::META));

        insta::assert_snapshot!(text);
    }

    #[test]
    fn a_command_has_three_names() {
        for name in ["api", "client.api"] {
            assert_eq!(lookup(&words(name)).map(Meta::command).as_deref(), Ok("client.api"));
        }
        assert_eq!(
            lookup(&words("issues list")).map(Meta::command).as_deref(),
            Ok("client.issues.list")
        );
        let error = lookup(&words("issues explode")).expect_err("not a command");
        assert_eq!(error.exit_code(), 2);
        assert_eq!(error.code(), "unknown_command");
    }
}
