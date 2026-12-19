//! The only module that writes to stdout and stderr.
//!
//! Rules of section 3.1 of docs/PLAN.md:
//!
//! - If stdout is not a TTY, or `--json` is set, or `MOTHTRAP_OUTPUT=json`,
//!   stdout holds one JSON envelope on one line. Otherwise stdout holds text.
//! - Messages, progress and warnings go to stderr.
//! - Color only on a TTY, and never when `NO_COLOR` is set.
//! - No prompt when stdin is not a TTY, `CI=true`, `--no-input` or
//!   `MOTHTRAP_NO_INPUT=1`.
//!
//! Other modules give their data to this module and never print.

use std::ffi::OsStr;
use std::io::{self, IsTerminal, Write};

use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::cli::GlobalArgs;
use crate::commands::Reply;
use crate::error::Error;

/// The schema version of the envelope.
pub const SCHEMA: u8 = 1;

/// One item of `errors` in the envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ErrorItem {
    pub code: String,
    pub message: String,
    pub fix: String,
    /// The exact command or URL to use next, or null.
    pub next: Option<String>,
}

/// The format of stdout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// One JSON envelope on one line.
    Json,
    /// Text for a person.
    Text,
}

impl Format {
    /// JSON when `--json` is set, when `MOTHTRAP_OUTPUT` is `json`, or when
    /// stdout is not a TTY.
    pub fn choose(json_flag: bool, output_env: Option<&str>, stdout_is_tty: bool) -> Self {
        if json_flag || output_env.is_some_and(|value| value.eq_ignore_ascii_case("json")) || !stdout_is_tty {
            Self::Json
        } else {
            Self::Text
        }
    }
}

/// True when the CLI can use color on stderr: stderr is a TTY and `NO_COLOR`
/// is not set to a value.
pub fn color_allowed(stderr_is_tty: bool, no_color: Option<&OsStr>) -> bool {
    stderr_is_tty && no_color.is_none_or(OsStr::is_empty)
}

/// True when the CLI can ask a person a question on stdin.
pub fn prompt_allowed(stdin_is_tty: bool, ci: Option<&str>, no_input_env: Option<&str>, no_input_flag: bool) -> bool {
    let ci = ci.is_some_and(|value| value.eq_ignore_ascii_case("true") || value == "1");
    let no_input_env = no_input_env.is_some_and(|value| value == "1" || value.eq_ignore_ascii_case("true"));
    stdin_is_tty && !ci && !no_input_env && !no_input_flag
}

/// The stderr channel for messages. It is `Copy`, so the HTTP client can keep one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Messages {
    /// `--quiet`: no messages and no warnings. Errors still show.
    pub quiet: bool,
    /// `--verbose`: also the request lines.
    pub verbose: bool,
    pub color: bool,
}

impl Messages {
    /// A message for a person, for example a progress line.
    pub fn info(&self, text: &str) {
        if !self.quiet {
            write_stderr(text);
        }
    }

    /// A warning.
    pub fn warn(&self, text: &str) {
        if !self.quiet {
            let label = self.paint("warning:", "33");
            write_stderr(&format!("{label} {text}"));
        }
    }

    /// A detail line that shows only with `--verbose`.
    pub fn detail(&self, text: &str) {
        if self.verbose {
            write_stderr(text);
        }
    }

    fn paint(self, text: &str, color: &str) -> String {
        if self.color {
            format!("\u{1b}[1;{color}m{text}\u{1b}[0m")
        } else {
            text.to_owned()
        }
    }
}

/// The output of one command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    format: Format,
    fields: Vec<String>,
    messages: Messages,
    prompt: bool,
}

impl Output {
    pub fn new(format: Format, fields: Vec<String>, messages: Messages, prompt: bool) -> Self {
        Self {
            format,
            fields,
            messages,
            prompt,
        }
    }

    /// Reads the TTY state and the environment, then applies the global flags.
    pub fn detect(global: &GlobalArgs) -> Self {
        let env = |key: &str| std::env::var(key).ok();
        let format = Format::choose(
            global.json,
            env("MOTHTRAP_OUTPUT").as_deref(),
            io::stdout().is_terminal(),
        );
        let messages = Messages {
            quiet: global.quiet,
            verbose: global.verbose,
            color: color_allowed(io::stderr().is_terminal(), std::env::var_os("NO_COLOR").as_deref()),
        };
        let prompt = prompt_allowed(
            io::stdin().is_terminal(),
            env("CI").as_deref(),
            env("MOTHTRAP_NO_INPUT").as_deref(),
            global.no_input,
        );
        let fields = global
            .fields
            .iter()
            .map(|field| field.trim().to_owned())
            .filter(|field| !field.is_empty())
            .collect();
        Self::new(format, fields, messages, prompt)
    }

    pub fn format(&self) -> Format {
        self.format
    }

    pub fn messages(&self) -> Messages {
        self.messages
    }

    /// True when the command can ask a person a question.
    pub fn can_prompt(&self) -> bool {
        self.prompt
    }

    /// Writes the result of a command that worked. `--fields` applies to `data`.
    pub fn success(&self, command: &str, data: Value) {
        let data = select_fields(data, &self.fields);
        match self.format {
            Format::Json => write_stdout(&envelope(command, &data, &[]).to_string()),
            Format::Text => write_stdout(&pretty(&data)),
        }
    }

    /// Writes the reply of a command that worked. `--fields` applies to `data`.
    pub fn reply(&self, command: &str, reply: Reply) {
        match (reply, self.format) {
            (Reply::Data(data) | Reply::Text { data, .. }, Format::Json) | (Reply::Data(data), Format::Text) => {
                self.success(command, data);
            }
            (Reply::Text { text, .. }, Format::Text) => write_stdout(&text),
            (Reply::Raw(text), _) => {
                let _ = io::stdout().lock().write_all(text.as_bytes());
            }
        }
    }

    /// Writes the error of a command that failed. In JSON mode the error goes
    /// into the envelope on stdout. In text mode it goes to stderr.
    pub fn failure(&self, command: &str, error: &Error) {
        let items = error.items();
        match self.format {
            Format::Json => write_stdout(&envelope(command, &Value::Null, &items).to_string()),
            Format::Text => {
                for item in &items {
                    let label = self.messages.paint("error:", "31");
                    write_stderr(&format!("{label} {}", item.message));
                    write_stderr(&format!("  fix: {}", item.fix));
                    if let Some(next) = &item.next {
                        write_stderr(&format!("  next: {next}"));
                    }
                }
            }
        }
    }
}

/// The envelope: `{"ok", "command", "schema", "data", "errors"}`. `ok` is true
/// when `errors` is empty.
pub fn envelope(command: &str, data: &Value, errors: &[ErrorItem]) -> Value {
    json!({
        "ok": errors.is_empty(),
        "command": command,
        "schema": SCHEMA,
        "data": data,
        "errors": errors,
    })
}

/// Keeps only `fields` in each record of `data`. No fields keeps everything.
///
/// The records are the items of a list, the items of `items` or `data` in an
/// object, or the object itself.
pub fn select_fields(data: Value, fields: &[String]) -> Value {
    if fields.is_empty() {
        return data;
    }
    match data {
        Value::Array(records) => Value::Array(
            records
                .into_iter()
                .map(|record| select_fields(record, fields))
                .collect(),
        ),
        Value::Object(mut object) => {
            for key in ["items", "data"] {
                if let Some(inner) = object.get_mut(key)
                    && (inner.is_array() || inner.is_object())
                {
                    *inner = select_fields(inner.take(), fields);
                    return Value::Object(object);
                }
            }
            let kept: Map<String, Value> = object.into_iter().filter(|(key, _)| fields.contains(key)).collect();
            Value::Object(kept)
        }
        other => other,
    }
}

/// Writes one line of text to stdout.
pub fn line(text: &str) {
    write_stdout(text);
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

// A failed write, for example to a closed pipe, changes nothing. The exit code
// tells the result.
fn write_stdout(text: &str) {
    let _ = writeln!(io::stdout().lock(), "{text}");
}

fn write_stderr(text: &str) {
    let _ = writeln!(io::stderr().lock(), "{text}");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn json_when_stdout_is_not_a_tty_or_with_the_flag_or_the_env() {
        assert_eq!(Format::choose(false, None, false), Format::Json);
        assert_eq!(Format::choose(true, None, true), Format::Json);
        assert_eq!(Format::choose(false, Some("json"), true), Format::Json);
        assert_eq!(Format::choose(false, Some("text"), true), Format::Text);
        assert_eq!(Format::choose(false, None, true), Format::Text);
    }

    #[test]
    fn no_color_without_a_tty_or_with_no_color() {
        assert!(color_allowed(true, None));
        assert!(color_allowed(true, Some(OsStr::new(""))));
        assert!(!color_allowed(true, Some(OsStr::new("1"))));
        assert!(!color_allowed(false, None));
    }

    #[test]
    fn no_prompt_without_a_tty_in_ci_or_with_no_input() {
        assert!(prompt_allowed(true, None, None, false));
        assert!(!prompt_allowed(false, None, None, false));
        assert!(!prompt_allowed(true, Some("true"), None, false));
        assert!(!prompt_allowed(true, None, Some("1"), false));
        assert!(!prompt_allowed(true, None, None, true));
        assert!(prompt_allowed(true, Some("false"), Some("0"), false));
    }

    #[test]
    fn the_envelope_keeps_the_key_order_of_the_server() {
        let text = envelope("client.api", &json!({"id": 1}), &[]).to_string();

        assert_eq!(
            text,
            r#"{"ok":true,"command":"client.api","schema":1,"data":{"id":1},"errors":[]}"#
        );
    }

    #[test]
    fn an_envelope_with_errors_is_not_ok() {
        let item = ErrorItem {
            code: "not_found".to_owned(),
            message: "Gone.".to_owned(),
            fix: "Check the id.".to_owned(),
            next: None,
        };

        let value = envelope("client.api", &Value::Null, &[item]);

        assert_eq!(value["ok"], false);
        assert_eq!(value["errors"][0]["next"], Value::Null);
    }

    #[test]
    fn fields_apply_to_a_list() {
        let data = json!([{"id": 1, "name": "a", "slug": "x"}, {"id": 2, "name": "b"}]);

        assert_eq!(
            select_fields(data, &fields(&["id", "slug"])),
            json!([{"id": 1, "slug": "x"}, {"id": 2}])
        );
    }

    #[test]
    fn fields_apply_to_the_items_of_a_page() {
        let data = json!({"items": [{"id": 1, "name": "a"}], "next_cursor": "c2"});

        assert_eq!(
            select_fields(data, &fields(&["id"])),
            json!({"items": [{"id": 1}], "next_cursor": "c2"})
        );
    }

    #[test]
    fn fields_apply_to_the_data_of_a_server_answer() {
        let data = json!({"data": {"id": 1, "name": "a"}});

        assert_eq!(select_fields(data, &fields(&["name"])), json!({"data": {"name": "a"}}));
    }

    #[test]
    fn no_fields_keeps_everything() {
        let data = json!({"id": 1, "name": "a"});

        assert_eq!(select_fields(data.clone(), &[]), data);
    }
}
