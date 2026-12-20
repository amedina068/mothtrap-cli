//! The guards of decision D1 in docs/PLAN.md. The server image also has a
//! binary with the name `mothtrap`, so the client CLI stops on the two
//! mistakes that this name makes easy:
//!
//! - A server command on the client, for example `mothtrap token:create`.
//!   The error names the `docker exec` line to run instead.
//! - The client CLI inside the server image.
//!
//! This module also turns a clap parse error into an [`Error`], so the
//! error goes into the JSON envelope.

use std::ffi::OsString;
use std::path::PathBuf;

use clap::error::{ContextKind, ContextValue, ErrorKind};

use crate::error::{Error, Kind};
use crate::registry::ROOT_COMMAND;

/// The file that tells that the CLI runs in the server image. Each service of
/// the image reads it, and the server wrapper `/usr/local/bin/mothtrap` reads
/// it too (`deploy/docker/mothtrap/` in the server repo). A normal computer or
/// CI runner does not have it.
pub const IMAGE_MARKER: &str = "/etc/mothtrap/env.sh";

/// The env variable that replaces [`IMAGE_MARKER`] in the tests. Only a debug
/// build reads it, so a release binary always checks the real path.
pub const IMAGE_MARKER_ENV: &str = "MOTHTRAP_CLI_IMAGE_MARKER";

/// The env variable of the container name in the compose files of the server.
pub const CONTAINER_ENV: &str = "MOTHTRAP_CONTAINER";

/// The container name of the server compose files and of INSTALL.md.
pub const DEFAULT_CONTAINER: &str = "mothtrap";

/// The server commands with no colon. A name with a colon, for example
/// `token:create`, is always a server command. The server `doctor` is not in
/// this list, because the client has its own `doctor`. Only
/// `doctor --fix` goes to the server (see [`from_clap`]).
const SERVER_COMMANDS: &[&str] = &["demo", "install", "migrate", "openapi", "serve", "setup-url", "status"];

/// The marker path to check.
fn image_marker() -> PathBuf {
    if cfg!(debug_assertions)
        && let Some(path) = std::env::var_os(IMAGE_MARKER_ENV)
    {
        return PathBuf::from(path);
    }
    PathBuf::from(IMAGE_MARKER)
}

/// The error when the client CLI runs in the server image, or `None`.
pub fn in_server_image() -> Option<Error> {
    let marker = image_marker();
    marker.exists().then(|| {
        Error::usage(
            "in_server_image",
            format!(
                "This is the Mothtrap client CLI, but it runs inside the Mothtrap server image ({} exists).",
                marker.display()
            ),
            "In the server container, run the server binary /usr/local/bin/mothtrap. Run the client CLI on your computer or in CI.",
        )
    })
}

/// True when `name` is a command of the server binary.
pub fn is_server_command(name: &str) -> bool {
    name.contains(':') || SERVER_COMMANDS.contains(&name)
}

/// The error for a server command typed on the client. `args` are the words
/// after the command name.
pub fn server_command(name: &str, args: &[String], container: Option<&str>) -> Error {
    let container = container
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(DEFAULT_CONTAINER);
    let mut words = vec![
        "docker".to_owned(),
        "exec".to_owned(),
        shell_quote(container),
        "mothtrap".to_owned(),
    ];
    words.extend(
        std::iter::once(name)
            .chain(args.iter().map(String::as_str))
            .map(shell_quote),
    );
    Error::usage(
        "server_command",
        format!("{name} is a command of the Mothtrap server. It runs in the server container, not in the client CLI."),
        format!(
            "Run it in the container with docker exec. If the container does not have the name {container}, change the name after docker exec."
        ),
    )
    .with_next(words.join(" "))
}

/// Quotes a word for a POSIX shell when it has a special character.
fn shell_quote(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c));
    if plain {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// The raw arguments of the binary, with the program name first.
#[derive(Debug, Clone)]
pub struct Invocation {
    args: Vec<String>,
}

impl Invocation {
    pub fn new(args: impl IntoIterator<Item = OsString>) -> Self {
        Self {
            args: args.into_iter().map(|arg| arg.to_string_lossy().into_owned()).collect(),
        }
    }

    /// True when `--json` comes before `--`.
    pub fn json_flag(&self) -> bool {
        self.args
            .iter()
            .skip(1)
            .take_while(|arg| *arg != "--")
            .any(|arg| arg == "--json")
    }

    /// The names of the client commands in the arguments, for example
    /// `["api"]`. Global flags and their values are skipped.
    pub fn command_path(&self, root: &clap::Command) -> Vec<String> {
        let value_flags: Vec<String> = root
            .get_arguments()
            .filter(|arg| arg.is_global_set() && arg.get_action().takes_values())
            .flat_map(|arg| {
                arg.get_long()
                    .map(|long| format!("--{long}"))
                    .into_iter()
                    .chain(arg.get_short().map(|short| format!("-{short}")))
            })
            .collect();
        let mut path = Vec::new();
        let mut command = root;
        let mut words = self.args.iter().skip(1);
        while let Some(word) = words.next() {
            if word == "--" {
                break;
            }
            if word.starts_with('-') {
                if value_flags.contains(word) {
                    words.next();
                }
                continue;
            }
            match command.find_subcommand(word) {
                Some(sub) => {
                    path.push(sub.get_name().to_owned());
                    command = sub;
                }
                None => break,
            }
        }
        path
    }

    /// The `command` value of the envelope for these arguments.
    pub fn envelope_command(&self, root: &clap::Command) -> String {
        let path = self.command_path(root);
        if path.is_empty() {
            ROOT_COMMAND.to_owned()
        } else {
            format!("{ROOT_COMMAND}.{}", path.join("."))
        }
    }

    /// The words after the first `name` in the arguments.
    fn after(&self, name: &str) -> Vec<String> {
        self.args
            .iter()
            .skip(1)
            .position(|arg| arg == name)
            .map(|index| self.args[index + 2..].to_vec())
            .unwrap_or_default()
    }
}

/// Turns a clap parse error into an [`Error`] with exit 2. `container` is the
/// value of [`CONTAINER_ENV`].
pub fn from_clap(error: &clap::Error, invocation: &Invocation, root: &clap::Command, container: Option<&str>) -> Error {
    let path = invocation.command_path(root);
    let help = if path.is_empty() {
        "mothtrap --help".to_owned()
    } else {
        format!("mothtrap {} --help", path.join(" "))
    };
    let clap_message = first_line(error);

    match error.kind() {
        ErrorKind::InvalidSubcommand => {
            let name = context_strings(error, ContextKind::InvalidSubcommand)
                .into_iter()
                .next()
                .unwrap_or_default();
            if path.is_empty() && is_server_command(&name) {
                return server_command(&name, &invocation.after(&name), container);
            }
            unknown_command(&name, &context_strings(error, ContextKind::SuggestedSubcommand), &path)
        }
        ErrorKind::UnknownArgument => {
            let flag = context_strings(error, ContextKind::InvalidArg);
            if path == ["doctor"] && flag.first().is_some_and(|flag| flag == "--fix") {
                return server_command("doctor", &invocation.after("doctor"), container);
            }
            let suggestions = context_strings(error, ContextKind::SuggestedArg);
            let message = match suggestions.first() {
                Some(suggestion) => format!("{clap_message}. The closest flag is {suggestion}."),
                None => format!("{clap_message}."),
            };
            Error::usage("unknown_flag", message, format!("Run {help} to see the flags.")).with_next(help)
        }
        ErrorKind::InvalidValue | ErrorKind::ValueValidation | ErrorKind::InvalidUtf8 => Error::usage(
            "invalid_value",
            format!("{clap_message}."),
            format!("Run {help} to see the values."),
        )
        .with_next(help),
        ErrorKind::MissingRequiredArgument => {
            let missing = context_strings(error, ContextKind::InvalidArg).join(", ");
            Error::usage(
                "missing_argument",
                format!("A required argument is missing: {missing}."),
                format!("Run {help} to see the arguments."),
            )
            .with_next(help)
        }
        ErrorKind::TooFewValues | ErrorKind::WrongNumberOfValues => Error::usage(
            "missing_argument",
            format!("{clap_message}."),
            format!("Run {help} to see the arguments."),
        )
        .with_next(help),
        ErrorKind::MissingSubcommand | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => Error::usage(
            "missing_command",
            "No command given.",
            "Give a command. Run mothtrap commands --json to see each command.",
        )
        .with_next("mothtrap commands --json"),
        _ => Error::usage("usage_error", format!("{clap_message}."), format!("Run {help}.")).with_next(help),
    }
}

/// The error of an unknown command, with the closest matches of clap.
fn unknown_command(name: &str, suggestions: &[String], path: &[String]) -> Error {
    let prefix = path.iter().fold(String::new(), |prefix, word| prefix + word + " ");
    let message = match suggestions {
        [] => format!("The client CLI has no command {prefix}{name}."),
        [one] => format!("The client CLI has no command {prefix}{name}. The closest command is {prefix}{one}."),
        many => format!(
            "The client CLI has no command {prefix}{name}. The closest commands are {}.",
            many.iter()
                .map(|one| format!("{prefix}{one}"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };
    let next = match suggestions.first() {
        Some(one) => format!("mothtrap {prefix}{one} --help"),
        None => "mothtrap commands --json".to_owned(),
    };
    Error::new(
        Kind::Usage,
        message,
        "Run mothtrap commands --json to see each command.",
    )
    .with_code("unknown_command")
    .with_next(next)
}

/// The first line of the clap message, with a capital letter, no `error: `
/// prefix and no final period.
fn first_line(error: &clap::Error) -> String {
    let text = error.render().to_string();
    let line = text.lines().next().unwrap_or_default().trim();
    let line = line.strip_prefix("error: ").unwrap_or(line).trim_end_matches('.');
    let mut chars = line.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn context_strings(error: &clap::Error, kind: ContextKind) -> Vec<String> {
    match error.get(kind) {
        Some(ContextValue::String(text)) => vec![text.clone()],
        Some(ContextValue::Strings(texts)) => texts.clone(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invocation(args: &[&str]) -> Invocation {
        Invocation::new(
            std::iter::once("mothtrap")
                .chain(args.iter().copied())
                .map(OsString::from),
        )
    }

    #[test]
    fn a_colon_or_a_known_name_is_a_server_command() {
        assert!(is_server_command("token:create"));
        assert!(is_server_command("migrate:status"));
        assert!(is_server_command("setup-url"));
        assert!(!is_server_command("issues"));
        assert!(!is_server_command("doctor"), "the client has its own doctor");
    }

    #[test]
    fn the_docker_exec_line_quotes_each_special_word() {
        let args = ["--name".to_owned(), "it's mine".to_owned(), String::new()];

        let error = server_command("token:create", &args, Some("my errors"));

        assert_eq!(
            error.next(),
            Some(r"docker exec 'my errors' mothtrap token:create --name 'it'\''s mine' ''")
        );
        assert_eq!(error.exit_code(), 2);
    }

    #[test]
    fn an_empty_container_name_uses_the_default() {
        let error = server_command("install", &[], Some(" "));

        assert_eq!(error.next(), Some("docker exec mothtrap mothtrap install"));
    }

    #[test]
    fn the_command_path_skips_the_global_flags_and_their_values() {
        let root = crate::registry::command();

        let run = invocation(&["--url", "https://x", "--json", "api", "GET", "/projects"]);
        assert_eq!(run.command_path(&root), ["api"]);
        assert_eq!(run.envelope_command(&root), "client.api");
        assert_eq!(invocation(&["--fields=id", "nope"]).envelope_command(&root), "client");
    }

    #[test]
    fn the_json_flag_counts_only_before_the_separator() {
        assert!(invocation(&["api", "--json"]).json_flag());
        assert!(!invocation(&["api", "--", "--json"]).json_flag());
    }
}
