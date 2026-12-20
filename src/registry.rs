//! The command metadata registry: one source of truth for each command.
//!
//! Clap gives the name path, the summary, the usage, the arguments and the
//! flags. Each command module adds a [`Meta`] with the facts that clap does
//! not have: the examples, the API route, the ability, the `data` shape, the
//! exit codes, and whether the command writes or needs a person.
//!
//! `mothtrap commands --json`, the examples of `--help` and the skill
//! generator (`cargo xtask skills`) read this registry.

use clap::builder::PossibleValue;
use clap::{Arg, ArgAction, CommandFactory};
use serde_json::{Value, json};

use crate::cli::Cli;
use crate::commands::{
    api, auth, completion, deploys, describe, doctor, events, issues, mcp, projects, releases, skills, sourcemaps,
};
use crate::error::Kind;

/// The facts of one command that clap does not have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meta {
    /// The name path under `mothtrap`, for example `&["issues", "list"]`.
    pub path: &'static [&'static str],
    /// Complete command lines. `--help` shows them, and the skills use them.
    /// Give two or more.
    pub examples: &'static [&'static str],
    /// The API route that the command calls, or `None` for a local command.
    pub endpoint: Option<&'static str>,
    /// The token ability that the route needs, or `None`.
    pub ability: Option<&'static str>,
    /// The shape of `data` in the envelope.
    pub data: &'static str,
    /// The exit codes other than 0 that the command can return.
    pub exit_codes: &'static [Kind],
    /// True when the command can change the server state or a local file.
    pub writes: bool,
    /// True when the command can stop with exit 15 so that a person acts.
    pub needs_person: bool,
}

impl Meta {
    /// The `command` value of the envelope: `client.` and the name path with
    /// dots, for example `client.issues.list`.
    pub fn command(&self) -> String {
        format!("client.{}", self.path.join("."))
    }

    /// The name path with spaces, for example `issues list`.
    pub fn name(&self) -> String {
        self.path.join(" ")
    }
}

/// Each command, in the order of `mothtrap commands`.
pub const REGISTRY: &[&Meta] = &[
    &auth::login::META,
    &auth::status::META,
    &auth::logout::META,
    &projects::list::META,
    &projects::show::META,
    &issues::list::META,
    &issues::show::META,
    &issues::resolve::META,
    &issues::unresolve::META,
    &issues::mute::META,
    &issues::assign::META,
    &issues::comment::META,
    &issues::comments::META,
    &events::list::META,
    &events::show::META,
    &releases::list::META,
    &sourcemaps::upload::META,
    &sourcemaps::list::META,
    &deploys::new::META,
    &skills::list::META,
    &skills::read::META,
    &skills::install::META,
    &skills::status::META,
    &skills::uninstall::META,
    &mcp::connect::META,
    &doctor::META,
    &api::META,
    &describe::META,
    &completion::META,
];

/// The `command` value of an envelope that belongs to no command, for example
/// the error of an unknown command.
pub const ROOT_COMMAND: &str = "client";

/// The clap tree with the examples of the registry in the help text. The
/// binary parses its arguments with this tree.
pub fn command() -> clap::Command {
    add_examples(Cli::command(), REGISTRY)
}

/// Finds the entry of a name path.
pub fn find(path: &[&str]) -> Option<&'static Meta> {
    REGISTRY.iter().copied().find(|meta| meta.path == path)
}

/// Adds the examples of each entry to the help text of its command. A group
/// command, for example `issues`, gets the first example of each command in
/// the group.
fn add_examples(root: clap::Command, registry: &[&Meta]) -> clap::Command {
    fn walk(mut command: clap::Command, path: &mut Vec<String>, registry: &[&Meta]) -> clap::Command {
        let names: Vec<String> = command.get_subcommands().map(|sub| sub.get_name().to_owned()).collect();
        for name in names {
            path.push(name.clone());
            command = command.mut_subcommand(&name, |sub| {
                let sub = walk(sub, path, registry);
                let examples = examples_for(path, registry);
                if examples.is_empty() {
                    sub
                } else {
                    sub.after_help(format!("Examples:\n  {}", examples.join("\n  ")))
                }
            });
            path.pop();
        }
        command
    }
    walk(root, &mut Vec::new(), registry)
}

/// The examples of the command at `path`. A group gets the first example of
/// each command under it.
fn examples_for(path: &[String], registry: &[&Meta]) -> Vec<&'static str> {
    if let Some(meta) = registry.iter().find(|meta| meta.path == path) {
        return meta.examples.to_vec();
    }
    registry
        .iter()
        .filter(|meta| meta.path.len() > path.len() && meta.path[..path.len()] == *path)
        .filter_map(|meta| meta.examples.first().copied())
        .collect()
}

/// The `data` of `mothtrap commands`: `{version, global_flags[], exit_codes[], commands[]}`.
pub fn describe_all() -> Value {
    let root = built();
    let global_flags: Vec<Value> = root
        .get_arguments()
        .filter(|arg| arg.is_global_set() && shown(arg))
        .map(describe_flag)
        .collect();
    let commands: Vec<Value> = REGISTRY.iter().map(|meta| describe_one(&root, meta)).collect();
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "global_flags": global_flags,
        "exit_codes": exit_code_table(),
        "commands": commands,
    })
}

/// The description of one command, as in the `commands` list.
pub fn describe(meta: &Meta) -> Value {
    describe_one(&built(), meta)
}

/// The exit code table of section 3.2 of the plan, with 0 first.
pub fn exit_code_table() -> Vec<Value> {
    let mut table = vec![json!({
        "code": 0,
        "name": "ok",
        "meaning": "Success, or no change.",
        "action": "Continue.",
    })];
    table.extend(Kind::ALL.iter().map(|kind| {
        json!({
            "code": kind.exit_code(),
            "name": kind.code(),
            "meaning": kind.meaning(),
            "action": kind.action(),
        })
    }));
    table
}

/// The clap tree after `build`, so each command knows its full usage line and
/// has the global flags.
fn built() -> clap::Command {
    let mut root = command();
    root.build();
    root
}

fn describe_one(root: &clap::Command, meta: &Meta) -> Value {
    let mut command = root.clone();
    for name in meta.path {
        command = match command.find_subcommand(name) {
            Some(sub) => sub.clone(),
            // The registry test makes sure that each path exists in the clap tree.
            None => return Value::Null,
        };
    }
    let usage = command.render_usage().to_string();
    let usage = usage.strip_prefix("Usage: ").unwrap_or(&usage).trim().to_owned();
    let arguments: Vec<Value> = command
        .get_arguments()
        .filter(|arg| arg.is_positional() && shown(arg))
        .map(describe_argument)
        .collect();
    let flags: Vec<Value> = command
        .get_arguments()
        .filter(|arg| !arg.is_positional() && !arg.is_global_set() && shown(arg))
        .map(describe_flag)
        .collect();
    let mut exit_codes = vec![0];
    exit_codes.extend(meta.exit_codes.iter().map(|kind| kind.exit_code()));

    json!({
        "name": meta.name(),
        "command": meta.command(),
        "summary": command.get_about().map(ToString::to_string).unwrap_or_default(),
        "usage": usage,
        "arguments": arguments,
        "flags": flags,
        "examples": meta.examples,
        "endpoint": meta.endpoint,
        "ability": meta.ability,
        "data": meta.data,
        "exit_codes": exit_codes,
        "writes": meta.writes,
        "needs_person": meta.needs_person,
    })
}

/// False for the flags that clap adds (`--help`) and for the version flag of
/// the root, which `commands` does not describe.
fn shown(arg: &Arg) -> bool {
    !arg.is_hide_set() && !matches!(arg.get_id().as_str(), "help" | "version")
}

fn describe_argument(arg: &Arg) -> Value {
    json!({
        "name": value_name(arg).unwrap_or_else(|| arg.get_id().as_str().to_uppercase()),
        "type": value_type(arg),
        "values": possible_values(arg),
        "required": arg.is_required_set(),
        "multiple": takes_many(arg),
        "help": help(arg),
    })
}

fn describe_flag(arg: &Arg) -> Value {
    let kind = value_type(arg);
    let defaults: Vec<String> = arg
        .get_default_values()
        .iter()
        .map(|value| value.to_string_lossy().into_owned())
        .collect();
    let default = match (kind, defaults.as_slice()) {
        ("bool", _) => Value::Bool(false),
        (_, []) => Value::Null,
        (_, [one]) => Value::from(one.as_str()),
        (_, many) => Value::from(many.to_vec()),
    };
    json!({
        "name": arg.get_long().map(|long| format!("--{long}")),
        "short": arg.get_short().map(|short| format!("-{short}")),
        "value_name": if kind == "bool" { None } else { value_name(arg) },
        "type": kind,
        "values": possible_values(arg),
        "default": default,
        "required": arg.is_required_set(),
        "help": help(arg),
    })
}

/// The type of the value: `bool`, `count`, `enum`, `list` or `string`. Clap
/// does not keep the Rust type, so the action and the value rules give it.
fn value_type(arg: &Arg) -> &'static str {
    match arg.get_action() {
        ArgAction::SetTrue | ArgAction::SetFalse => "bool",
        ArgAction::Count => "count",
        _ if !arg.get_possible_values().is_empty() => "enum",
        _ if takes_many(arg) => "list",
        _ => "string",
    }
}

fn takes_many(arg: &Arg) -> bool {
    matches!(arg.get_action(), ArgAction::Append)
        || arg.get_value_delimiter().is_some()
        || arg.get_num_args().is_some_and(|range| range.max_values() > 1)
}

fn possible_values(arg: &Arg) -> Vec<String> {
    if matches!(arg.get_action(), ArgAction::SetTrue | ArgAction::SetFalse) {
        return Vec::new();
    }
    arg.get_possible_values()
        .iter()
        .filter(|value| !value.is_hide_set())
        .map(PossibleValue::get_name)
        .map(str::to_owned)
        .collect()
}

fn value_name(arg: &Arg) -> Option<String> {
    arg.get_value_names()
        .map(|names| names.iter().map(ToString::to_string).collect::<Vec<_>>().join(" "))
}

fn help(arg: &Arg) -> String {
    arg.get_help().map(ToString::to_string).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The name paths of the commands with no subcommand.
    fn leaf_paths(command: &clap::Command, path: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
        for sub in command.get_subcommands() {
            path.push(sub.get_name().to_owned());
            if sub.has_subcommands() {
                leaf_paths(sub, path, out);
            } else {
                out.push(path.clone());
            }
            path.pop();
        }
    }

    #[test]
    fn each_clap_command_has_one_entry_and_each_entry_has_a_command() {
        let mut leaves = Vec::new();
        leaf_paths(&Cli::command(), &mut Vec::new(), &mut leaves);
        let entries: Vec<Vec<String>> = REGISTRY
            .iter()
            .map(|meta| meta.path.iter().map(|name| (*name).to_owned()).collect())
            .collect();

        for leaf in &leaves {
            let count = entries.iter().filter(|entry| *entry == leaf).count();
            assert_eq!(count, 1, "the command {leaf:?} needs one META entry in REGISTRY");
        }
        for entry in &entries {
            assert!(leaves.contains(entry), "the entry {entry:?} has no clap command");
        }
    }

    #[test]
    fn each_entry_has_two_examples_of_its_own_command() {
        for meta in REGISTRY {
            assert!(meta.examples.len() >= 2, "{} needs two or more examples", meta.name());
            for example in meta.examples {
                assert!(
                    example.contains(&format!("mothtrap {}", meta.name())),
                    "the example {example:?} must run mothtrap {}",
                    meta.name()
                );
            }
        }
    }

    #[test]
    fn the_exit_codes_of_an_entry_are_unique_and_sorted() {
        for meta in REGISTRY {
            let codes: Vec<u8> = meta.exit_codes.iter().map(|kind| kind.exit_code()).collect();
            let mut sorted = codes.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(codes, sorted, "{}", meta.name());
            assert!(codes.contains(&2), "{} can always exit 2", meta.name());
        }
    }

    #[test]
    fn a_group_gets_the_first_example_of_each_command() {
        const LIST: Meta = Meta {
            path: &["issues", "list"],
            examples: &["mothtrap issues list", "mothtrap issues list --all"],
            endpoint: None,
            ability: None,
            data: "",
            exit_codes: &[Kind::Usage],
            writes: false,
            needs_person: false,
        };
        const SHOW: Meta = Meta {
            path: &["issues", "show"],
            examples: &["mothtrap issues show 42", "mothtrap issues show MOTH-1"],
            ..LIST
        };
        let root = clap::Command::new("mothtrap").subcommand(
            clap::Command::new("issues")
                .subcommand(clap::Command::new("list"))
                .subcommand(clap::Command::new("show")),
        );

        let mut root = add_examples(root, &[&LIST, &SHOW]);

        let issues = root.find_subcommand_mut("issues").expect("issues");
        let help = issues.render_help().to_string();
        assert!(
            help.contains("Examples:\n  mothtrap issues list\n  mothtrap issues show 42"),
            "{help}"
        );
        let list = issues.find_subcommand_mut("list").expect("list");
        assert!(list.render_help().to_string().contains("mothtrap issues list --all"));
    }

    #[test]
    fn the_envelope_name_has_the_client_prefix() {
        assert_eq!(api::META.command(), "client.api");
        assert_eq!(
            find(&["commands"]).map(Meta::command).as_deref(),
            Some("client.commands")
        );
        assert_eq!(find(&["nope"]), None);
    }
}
