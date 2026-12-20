//! `mothtrap commands`, `mothtrap completion` and the examples of `--help`.

mod support;

use serde_json::Value;

use support::Cli;

/// The `data` of `commands --json`, with the version replaced, so a version
/// bump does not change the snapshot.
fn registry_data() -> Value {
    let run = Cli::new().args(["commands", "--json"]).run_blocking();
    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], true);
    assert_eq!(envelope["command"], "client.commands");
    let mut data = envelope["data"].clone();
    assert_eq!(data["version"], env!("CARGO_PKG_VERSION"));
    data["version"] = Value::from("[version]");
    data
}

#[test]
fn commands_json_matches_the_snapshot() {
    let data = registry_data();

    insta::assert_snapshot!(serde_json::to_string_pretty(&data).expect("JSON"));
}

#[test]
fn commands_json_describes_each_command() {
    let data = registry_data();
    let commands = data["commands"].as_array().expect("a list of commands");
    let names: Vec<&str> = commands.iter().filter_map(|command| command["name"].as_str()).collect();

    assert_eq!(
        names,
        [
            "auth login",
            "auth status",
            "auth logout",
            "projects list",
            "projects show",
            "issues list",
            "issues show",
            "issues resolve",
            "issues unresolve",
            "issues mute",
            "issues assign",
            "issues comment",
            "issues comments",
            "events list",
            "events show",
            "releases list",
            "sourcemaps upload",
            "sourcemaps list",
            "deploys new",
            "skills list",
            "skills read",
            "skills install",
            "skills status",
            "skills uninstall",
            "mcp connect",
            "doctor",
            "api",
            "commands",
            "completion"
        ]
    );
    for command in commands {
        let name = command["name"].as_str().expect("a name");
        assert_eq!(
            command["command"],
            format!("client.{}", name.replace(' ', ".")),
            "{name}"
        );
        assert!(
            command["summary"].as_str().is_some_and(|text| !text.is_empty()),
            "{name}"
        );
        assert!(
            command["examples"].as_array().is_some_and(|items| items.len() >= 2),
            "{name}"
        );
        assert_eq!(command["exit_codes"][0], 0, "{name}");
        assert!(command["writes"].is_boolean(), "{name}");
        assert!(command["needs_person"].is_boolean(), "{name}");
    }
    let codes: Vec<u64> = data["exit_codes"]
        .as_array()
        .expect("the exit code table")
        .iter()
        .filter_map(|item| item["code"].as_u64())
        .collect();
    assert_eq!(
        codes,
        [0, 1, 2, 3, 10, 11, 12, 13, 15, 20, 21, 22, 23, 30, 31, 32, 33, 40]
    );
}

#[test]
fn the_api_command_has_its_flags_from_clap() {
    let data = registry_data();
    let api = data["commands"]
        .as_array()
        .expect("a list of commands")
        .iter()
        .find(|command| command["name"] == "api")
        .expect("the api command");

    assert_eq!(api["usage"], "mothtrap api [OPTIONS] <METHOD> <PATH>");
    let arguments: Vec<&str> = api["arguments"]
        .as_array()
        .expect("arguments")
        .iter()
        .filter_map(|argument| argument["name"].as_str())
        .collect();
    assert_eq!(arguments, ["METHOD", "PATH"]);
    let data_flag = &api["flags"][0];
    assert_eq!(data_flag["name"], "--data");
    assert_eq!(data_flag["short"], "-d");
    assert_eq!(data_flag["type"], "string");
    let paginate = &api["flags"][1];
    assert_eq!(paginate["name"], "--paginate");
    assert_eq!(paginate["type"], "bool");
    assert_eq!(paginate["default"], false);
}

#[test]
fn commands_with_a_name_shows_one_command() {
    let run = Cli::new().args(["commands", "api", "--json"]).run_blocking();

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["command"], "client.commands");
    assert_eq!(envelope["data"]["name"], "api");
    assert_eq!(envelope["data"]["command"], "client.api");
}

#[test]
fn commands_with_an_unknown_name_exits_2() {
    let run = Cli::new().args(["commands", "comand"]).run_blocking();

    assert_eq!(run.code, Some(2), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], false);
    assert_eq!(envelope["errors"][0]["code"], "unknown_command");
    assert_eq!(envelope["errors"][0]["next"], "mothtrap commands");
}

#[test]
fn the_group_help_shows_the_first_example_of_each_command() {
    let run = Cli::new().args(["projects", "--help"]).run_blocking();

    assert_eq!(run.code, Some(0), "{run:?}");
    assert!(
        run.stdout
            .contains("Examples:\n  mothtrap projects list\n  mothtrap projects show 12"),
        "{}",
        run.stdout
    );
}

#[test]
fn completion_for_bash_prints_a_script() {
    let run = Cli::new().args(["completion", "bash"]).run_blocking();

    assert_eq!(run.code, Some(0), "{run:?}");
    assert!(run.stdout.contains("_mothtrap()"), "{}", run.stdout);
    assert!(run.stdout.contains("completion"), "{}", run.stdout);
}

#[test]
fn completion_works_for_each_shell() {
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let run = Cli::new().args(["completion", shell]).run_blocking();

        assert_eq!(run.code, Some(0), "{shell}: {run:?}");
        assert!(run.stdout.contains("mothtrap"), "{shell}");
    }
}

#[test]
fn completion_for_an_unknown_shell_exits_2() {
    let run = Cli::new().args(["completion", "tcsh"]).run_blocking();

    assert_eq!(run.code, Some(2), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "invalid_value");
}

#[test]
fn each_help_shows_examples() {
    let mut paths: Vec<Vec<&str>> = vec![Vec::new()];
    paths.extend(mothtrap_cli::registry::REGISTRY.iter().map(|meta| meta.path.to_vec()));

    for path in paths {
        let mut args = path.clone();
        args.push("--help");
        let run = Cli::new().args(args).run_blocking();

        assert_eq!(run.code, Some(0), "{path:?}: {run:?}");
        let examples = run.stdout.split("Examples:").nth(1).unwrap_or_default();
        let count = examples
            .lines()
            .filter(|line| line.trim_start().starts_with("mothtrap "))
            .count();
        assert!(count >= 2, "{path:?} has {count} examples:\n{}", run.stdout);
    }
}
