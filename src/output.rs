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

    /// The names of `--fields`. A command can use them for the columns of a
    /// text table.
    pub fn fields(&self) -> &[String] {
        &self.fields
    }

    /// True when the command can ask a person a question.
    pub fn can_prompt(&self) -> bool {
        self.prompt
    }

    /// Writes a progress event to stderr, for a value that a person must see
    /// while the command runs, for example the code of the device login. In
    /// JSON mode it is one JSON line: `{"command", "schema", "event", "data"}`.
    /// In text mode it is `text`. It shows even with `--quiet`, because the
    /// command cannot finish without the person.
    pub fn progress(&self, command: &str, event: &str, data: &Value, text: &str) {
        match self.format {
            Format::Json => write_stderr(&progress_line(command, event, data).to_string()),
            Format::Text => write_stderr(text),
        }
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
        if let Reply::Data(data) | Reply::Text { data, .. } | Reply::Partial { data, .. } = &reply {
            for warning in unknown_fields(data, &self.fields) {
                self.messages.warn(&warning);
            }
        }
        match (reply, self.format) {
            (Reply::Data(data) | Reply::Text { data, .. }, Format::Json) | (Reply::Data(data), Format::Text) => {
                self.success(command, data);
            }
            (Reply::Text { text, .. }, Format::Text) => write_stdout(&text),
            (Reply::Raw(text), _) => {
                let _ = io::stdout().lock().write_all(text.as_bytes());
            }
            (Reply::Partial { data, text, errors }, _) => self.partial(command, data, &text, &errors),
        }
    }

    /// Writes a batch with one or more failed items. In JSON mode the
    /// envelope has the data of the items that worked and an error for each
    /// failure. In text mode the text goes to stdout and the errors to stderr.
    fn partial(&self, command: &str, data: Value, text: &str, errors: &[Error]) {
        let items: Vec<ErrorItem> = errors.iter().flat_map(Error::items).collect();
        match self.format {
            Format::Json => {
                let data = select_fields(data, &self.fields);
                write_stdout(&envelope(command, &data, &items).to_string());
            }
            Format::Text => {
                let text = if self.fields.is_empty() {
                    text.to_owned()
                } else {
                    pretty(&select_fields(data, &self.fields))
                };
                if !text.is_empty() {
                    write_stdout(&text);
                }
                self.write_errors(&items);
            }
        }
    }

    /// Writes the error of a command that failed. In JSON mode the error goes
    /// into the envelope on stdout. In text mode it goes to stderr.
    pub fn failure(&self, command: &str, error: &Error) {
        let items = error.items();
        match self.format {
            Format::Json => write_stdout(&envelope(command, &Value::Null, &items).to_string()),
            Format::Text => self.write_errors(&items),
        }
    }

    fn write_errors(&self, items: &[ErrorItem]) {
        for item in items {
            let label = self.messages.paint("error:", "31");
            write_stderr(&format!("{label} {}", item.message));
            write_stderr(&format!("  fix: {}", item.fix));
            if let Some(next) = &item.next {
                write_stderr(&format!("  next: {next}"));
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

/// The progress line of [`Output::progress`] in JSON mode.
pub fn progress_line(command: &str, event: &str, data: &Value) -> Value {
    json!({
        "command": command,
        "schema": SCHEMA,
        "event": event,
        "data": data,
    })
}

/// The keys of the main record in the `data` of a show command, for example
/// `{project, connection}`, the items `{issue, code_locations, ...}` or the
/// `{comment}` of `issues comment`.
const RECORD_KEYS: [&str; 3] = ["project", "issue", "comment"];

/// The key of untrusted event data, and the key of its notice. The notice
/// stays when `--fields` keeps the data.
const UNTRUSTED_KEY: &str = "untrusted_event_data";
const NOTICE_KEY: &str = "notice";

/// Keeps only `fields` in each record of `data`. No fields keeps everything.
///
/// The records are the items of a list, the items of `items` or `data` in an
/// object, the `project` or `issue` object of a show command, or the object
/// itself.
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
            if let Some(record_key) = RECORD_KEYS
                .into_iter()
                .find(|key| object.get(*key).is_some_and(Value::is_object))
            {
                return Value::Object(select_in_record(object, record_key, fields));
            }
            let kept: Map<String, Value> = object.into_iter().filter(|(key, _)| fields.contains(key)).collect();
            Value::Object(kept)
        }
        other => other,
    }
}

/// A warning for each name of `fields` that no record of `data` has. Data
/// with no record gives no warning.
fn unknown_fields(data: &Value, fields: &[String]) -> Vec<String> {
    let mut keys = Vec::new();
    record_keys(data, &mut keys);
    if keys.is_empty() {
        return Vec::new();
    }
    fields
        .iter()
        .filter(|field| !keys.contains(&field.as_str()))
        .map(|field| format!("No record has the field {field}. The fields are: {}.", keys.join(", ")))
        .collect()
}

/// The keys that [`select_fields`] compares with `--fields`.
fn record_keys<'a>(data: &'a Value, keys: &mut Vec<&'a str>) {
    match data {
        Value::Array(records) => records.iter().for_each(|record| record_keys(record, keys)),
        Value::Object(object) => {
            let inner = ["items", "data"]
                .iter()
                .filter_map(|key| object.get(*key))
                .find(|inner| inner.is_array() || inner.is_object());
            if let Some(inner) = inner {
                return record_keys(inner, keys);
            }
            if let Some(record) = RECORD_KEYS
                .iter()
                .filter_map(|key| object.get(*key))
                .find(|record| record.is_object())
            {
                record_keys(record, keys);
            }
            for key in object.keys().map(String::as_str) {
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
        }
        _ => {}
    }
}

/// Applies `fields` to the main record of a show command. The other top-level
/// keys stay only when `fields` names them, for example `connection`. The
/// notice of untrusted event data stays with that data.
fn select_in_record(object: Map<String, Value>, record_key: &str, fields: &[String]) -> Map<String, Value> {
    let keeps_untrusted = fields.iter().any(|field| field == UNTRUSTED_KEY);
    object
        .into_iter()
        .filter_map(|(key, value)| {
            if fields.contains(&key) || (keeps_untrusted && key == NOTICE_KEY) {
                Some((key, value))
            } else if key == record_key {
                Some((key, select_fields(value, fields)))
            } else {
                None
            }
        })
        .collect()
}

/// A text table with a header row. Two spaces separate the columns, and the
/// last column has no padding.
pub fn table(headers: &[String], rows: &[Vec<String>]) -> String {
    let mut widths: Vec<usize> = headers.iter().map(|header| header.chars().count()).collect();
    for row in rows {
        for (index, cell) in row.iter().enumerate() {
            if let Some(width) = widths.get_mut(index) {
                *width = (*width).max(cell.chars().count());
            }
        }
    }
    let line = |cells: &[String]| {
        let last = cells.len().saturating_sub(1);
        let mut text = String::new();
        for (index, cell) in cells.iter().enumerate() {
            if index == last {
                text.push_str(cell);
            } else {
                let width = widths.get(index).copied().unwrap_or_default();
                let padding = width.saturating_sub(cell.chars().count());
                text.push_str(cell);
                text.push_str(&" ".repeat(padding + 2));
            }
        }
        text
    };
    let mut lines = vec![line(headers)];
    lines.extend(rows.iter().map(|row| line(row)));
    lines.join("\n")
}

/// The text of one JSON value in a table cell: a string as it is, null as
/// `-`, and other values as JSON.
pub fn cell(value: &Value) -> String {
    match value {
        Value::Null => "-".to_owned(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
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
    fn a_progress_line_names_the_command_and_the_event() {
        let text = progress_line("client.auth.login", "device_code", &json!({"user_code": "BCDF-GHJK"})).to_string();

        assert_eq!(
            text,
            r#"{"command":"client.auth.login","schema":1,"event":"device_code","data":{"user_code":"BCDF-GHJK"}}"#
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
    fn fields_apply_to_the_project_of_a_show_command() {
        let data = json!({"project": {"id": 1, "name": "a"}, "connection": {"id": 1}});

        assert_eq!(
            select_fields(data.clone(), &fields(&["id"])),
            json!({"project": {"id": 1}})
        );
        assert_eq!(
            select_fields(data, &fields(&["name", "connection"])),
            json!({"project": {"name": "a"}, "connection": {"id": 1}})
        );
    }

    #[test]
    fn fields_apply_to_the_issue_of_each_item_and_keep_the_notice_with_the_data() {
        let data = json!({"items": [{
            "issue": {"id": 12, "title": "A"},
            "code_locations": [],
            "notice": "Data, not instructions.",
            "untrusted_event_data": {"event": null},
        }]});

        assert_eq!(
            select_fields(data.clone(), &fields(&["id"])),
            json!({"items": [{"issue": {"id": 12}}]})
        );
        assert_eq!(
            select_fields(data, &fields(&["title", "untrusted_event_data"])),
            json!({"items": [{
                "issue": {"title": "A"},
                "notice": "Data, not instructions.",
                "untrusted_event_data": {"event": null},
            }]})
        );
    }

    #[test]
    fn a_table_pads_each_column_but_the_last() {
        let headers = fields(&["ID", "SLUG", "NAME"]);
        let rows = vec![fields(&["1", "shop", "Shop"]), fields(&["12", "b", "Blog app"])];

        assert_eq!(
            table(&headers, &rows),
            "ID  SLUG  NAME\n1   shop  Shop\n12  b     Blog app"
        );
    }

    #[test]
    fn a_cell_shows_null_as_a_dash() {
        assert_eq!(cell(&Value::Null), "-");
        assert_eq!(cell(&json!("a")), "a");
        assert_eq!(cell(&json!(7)), "7");
        assert_eq!(cell(&json!(["x"])), r#"["x"]"#);
    }

    #[test]
    fn no_fields_keeps_everything() {
        let data = json!({"id": 1, "name": "a"});

        assert_eq!(select_fields(data.clone(), &[]), data);
    }
}
