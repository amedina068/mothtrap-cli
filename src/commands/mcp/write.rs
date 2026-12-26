//! `mcp connect --write`: apply the config of each client.
//!
//! - Claude Code: run `claude mcp add --scope user`, so the server is in all
//!   folders. `claude mcp get mothtrap` shows the entry that Claude Code uses
//!   in the current folder. An entry of only this folder hides the entry for
//!   all folders. The CLI removes it only when it is equal to the new entry.
//!   An entry that points to another URL stays.
//! - Codex and Cursor: change the `mothtrap` entry of the config file. The
//!   other entries stay. A file with the same entry does not change. Before
//!   a change to a file, the CLI copies it to `<file>.bak.<unix seconds>`.
//!   It writes the new text to a temp file, then renames the temp file.
//! - A file that the CLI cannot parse does not change. The error has exit
//!   code 40.
//!
//! Each config holds only the name of a variable, never the token. A Codex or
//! Cursor config of an older CLI has `MOTHTRAP_TOKEN`. It stays, because the
//! env of the person has that variable.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};
use toml_edit::{DocumentMut, InlineTable, Item, Table, TableLike};

use super::lines::{Client, Instance, SERVER_NAME, TOKEN_ENV};
use crate::error::Error;

/// The change that `--write` made for one client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// `claude mcp add` added the server.
    Added,
    /// The CLI made a new config file.
    Created,
    /// The CLI changed the config file, after a backup.
    Updated,
    /// The config already had the entry. The CLI changed nothing.
    Unchanged,
}

impl Change {
    pub fn name(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Created => "created",
            Self::Updated => "updated",
            Self::Unchanged => "unchanged",
        }
    }
}

/// One item of `data.written`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub client: &'static str,
    /// The path of the config file, or the `claude mcp add` line.
    pub target: String,
    pub change: Change,
    pub backup: Option<PathBuf>,
    /// What the person must know about the Claude Code entry of this folder.
    pub note: Option<String>,
    /// The command that removes the entry of this folder.
    pub next: Option<String>,
}

impl Written {
    pub fn to_json(&self) -> Value {
        json!({
            "client": self.client,
            "target": self.target,
            "change": self.change.name(),
            "backup": self.backup.as_ref().map(|path| path.display().to_string()),
            "note": self.note,
            "next": self.next,
        })
    }
}

/// The part of the Claude Code config that holds an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// Only the current folder.
    Local,
    /// The `.mcp.json` file of the current folder.
    Project,
    /// All the folders of the person.
    User,
    /// A scope that the CLI does not know, for example a plugin.
    Other,
}

/// The entry that `claude mcp get mothtrap` shows.
#[derive(Debug, PartialEq, Eq)]
struct Entry {
    scope: Scope,
    url: Option<String>,
    /// True when the header has the env reference of the CLI. Claude Code
    /// shows a stored token as `[REDACTED]`.
    reference: bool,
    /// True when the entry can have more than the new entry, for example a
    /// second header. Then the CLI does not remove it.
    more: bool,
}

/// The lines of `claude mcp get` that each HTTP entry has. The first line is
/// the name of the entry, and the last line tells how to remove it.
const ENTRY_LINES: [&str; 7] = [
    "Scope:",
    "Status:",
    "Issue:",
    "Type: http",
    "URL:",
    "Headers:",
    "Authorization:",
];

impl Entry {
    /// The entry that `claude mcp get` printed. A message on stderr can name
    /// a setting that stdout does not show, for example `headersHelper`.
    fn read(output: &Output) -> Self {
        let mut entry = Self::parse(&String::from_utf8_lossy(&output.stdout));
        entry.more |= !output.stderr.trim_ascii().is_empty();
        entry
    }

    fn parse(text: &str) -> Self {
        let value = |key: &str| {
            text.lines()
                .find_map(|line| line.trim().strip_prefix(key))
                .map(|value| value.trim().to_owned())
        };
        let scope = value("Scope:").unwrap_or_default().to_lowercase();
        Self {
            scope: if scope.starts_with("local") {
                Scope::Local
            } else if scope.starts_with("project") {
                Scope::Project
            } else if scope.starts_with("user") {
                Scope::User
            } else {
                Scope::Other
            },
            url: value("URL:"),
            reference: value("Authorization:").is_some_and(|header| header == format!("Bearer ${{{TOKEN_ENV}}}")),
            more: text
                .lines()
                .map(str::trim)
                .skip(1)
                .take_while(|line| !line.starts_with("To remove this server"))
                .any(|line| !line.is_empty() && !ENTRY_LINES.iter().any(|known| line.starts_with(known))),
        }
    }
}

/// Adds the server to Claude Code for all folders. If the `claude` binary is
/// not on PATH, the error has exit code 40 and `next` has the line.
pub fn claude(instance: &Instance) -> Result<Written, Error> {
    let found = run_claude(instance, &["mcp", "get", SERVER_NAME])?;
    let entry = found.status.success().then(|| Entry::read(&found));
    let url = instance.mcp_url();

    match entry {
        None => {
            let change = if add_to_claude(instance)? {
                Change::Added
            } else {
                Change::Unchanged
            };
            Ok(claude_written(instance, change))
        }
        Some(entry) if matches!(entry.scope, Scope::Local | Scope::Project) => folder_entry(instance, &entry),
        Some(entry) if entry.url.as_ref().is_some_and(|found| *found != url) => Err(claude_other_url(entry.scope)),
        Some(_) => Ok(claude_written(instance, Change::Unchanged)),
    }
}

/// Adds the server for all folders when the current folder has its own entry.
fn folder_entry(instance: &Instance, entry: &Entry) -> Result<Written, Error> {
    let added = add_to_claude(instance)?;
    let same_url = entry.url.as_deref() == Some(instance.mcp_url().as_str());
    let change = if added { Change::Added } else { Change::Unchanged };
    let mut written = claude_written(instance, change);

    // Only an equal entry goes, so nothing is lost.
    if added && entry.scope == Scope::Local && same_url && entry.reference && !entry.more {
        let removed = run_claude(instance, &["mcp", "remove", "--scope", "local", SERVER_NAME])?;
        if removed.status.success() {
            written.note = Some("The CLI removed the old entry, which worked only in this folder.".to_owned());
            return Ok(written);
        }
    }

    let mut note =
        "This folder has its own entry, which works only in this folder. Claude Code uses it before the entry for all folders."
            .to_owned();
    if entry.scope == Scope::Project {
        note.push_str(" It is in .mcp.json, and other persons can use this file.");
    }
    if entry.url.is_some() && !same_url {
        note.push_str(" It points to another URL.");
    } else if !entry.reference {
        note.push_str(" It holds its own token.");
    }
    if entry.more {
        note.push_str(" It has other settings, for example a header.");
    }
    if !added {
        note.push_str(" After you remove it, run this command again to check the entry for all folders.");
    }
    written.note = Some(note);
    written.next = Some(remove_command(entry.scope));
    Ok(written)
}

/// Runs `claude mcp add`. The result is false when the entry for all folders
/// exists.
fn add_to_claude(instance: &Instance) -> Result<bool, Error> {
    let arguments = instance.claude_args();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let output = run_claude(instance, &arguments)?;
    if output.status.success() {
        return Ok(true);
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.contains("already exists") {
        return Ok(false);
    }
    let first = stderr.lines().find(|line| !line.trim().is_empty()).unwrap_or_default();
    Err(claude_failed(
        instance,
        &format!("stopped with {} ({})", output.status, first.trim()),
    ))
}

fn run_claude(instance: &Instance, arguments: &[&str]) -> Result<Output, Error> {
    Command::new("claude")
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| match error.kind() {
            ErrorKind::NotFound => claude_not_found(instance),
            _ => claude_failed(instance, &format!("cannot start ({error})")),
        })
}

fn claude_written(instance: &Instance, change: Change) -> Written {
    Written {
        client: "claude",
        target: instance.claude_command(),
        change,
        backup: None,
        note: None,
        next: None,
    }
}

/// The command that removes an entry. For an unknown scope, the command that
/// shows it.
fn remove_command(scope: Scope) -> String {
    match scope {
        Scope::Local => format!("claude mcp remove --scope local {SERVER_NAME}"),
        Scope::Project => format!("claude mcp remove --scope project {SERVER_NAME}"),
        Scope::User => format!("claude mcp remove --scope user {SERVER_NAME}"),
        Scope::Other => format!("claude mcp get {SERVER_NAME}"),
    }
}

/// The entry for all folders points to another instance, so it stays.
fn claude_other_url(scope: Scope) -> Error {
    Error::file(
        "claude_other_url",
        "Claude Code has an MCP server with the name mothtrap that points to another URL. The CLI did not change it.",
        "To see the URL, run claude mcp get mothtrap. To replace the entry, run the line in next. Then run this command again.",
    )
    .with_next(remove_command(scope))
}

fn claude_not_found(instance: &Instance) -> Error {
    Error::file(
        "claude_not_found",
        "The claude command is not on PATH. The CLI did not add the MCP server to Claude Code.",
        format!(
            "Install Claude Code, or run the line in next. The single quotes keep ${{{TOKEN_ENV}}} as text, so the token does not go into the Claude Code config."
        ),
    )
    .with_next(instance.claude_command_literal())
}

fn claude_failed(instance: &Instance, what: &str) -> Error {
    Error::file(
        "claude_failed",
        format!("The claude command {what}. The CLI did not add the MCP server to Claude Code."),
        "Read the error of claude, then run the line in next.",
    )
    .with_next(instance.claude_command_literal())
}

/// Sets the `mothtrap` entry of `mcpServers` in the Cursor config file.
pub fn cursor(path: &Path, instance: &Instance) -> Result<Written, Error> {
    let entry = instance.cursor_entry(Client::Cursor.token_env());
    let original = read(path)?;
    let mut root = match original.as_deref() {
        None => Value::Object(Map::new()),
        Some(text) if text.trim().is_empty() => Value::Object(Map::new()),
        Some(text) => {
            serde_json::from_str(text).map_err(|error| malformed(path, &format!("the JSON is not valid ({error})")))?
        }
    };
    let Some(object) = root.as_object_mut() else {
        return Err(malformed(path, "the file is not a JSON object"));
    };
    let servers = object.entry("mcpServers").or_insert_with(|| Value::Object(Map::new()));
    let Some(servers) = servers.as_object_mut() else {
        return Err(malformed(path, "mcpServers is not a JSON object"));
    };
    let old = instance.cursor_entry(TOKEN_ENV);
    if servers
        .get(SERVER_NAME)
        .is_some_and(|found| *found == entry || *found == old)
    {
        return Ok(unchanged("cursor", path));
    }
    servers.insert(SERVER_NAME.to_owned(), entry);

    let mut text = serde_json::to_string_pretty(&root)
        .map_err(|error| malformed(path, &format!("the CLI cannot write the JSON ({error})")))?;
    text.push('\n');
    save("cursor", path, original.is_some(), &text)
}

/// Sets the `[mcp_servers.mothtrap]` table in the Codex config file. The
/// comments and the order of the other entries stay.
pub fn codex(path: &Path, instance: &Instance) -> Result<Written, Error> {
    let url = instance.mcp_url();
    let original = read(path)?;
    let mut document: DocumentMut = original
        .as_deref()
        .unwrap_or_default()
        .parse()
        .map_err(|error| malformed(path, &format!("the TOML is not valid ({error})")))?;

    let servers = document.entry("mcp_servers").or_insert_with(|| {
        let mut table = Table::new();
        table.set_implicit(true);
        Item::Table(table)
    });
    let inline_parent = !servers.is_table();
    let Some(servers) = servers.as_table_like_mut() else {
        return Err(malformed(path, "mcp_servers is not a table"));
    };
    match servers.get(SERVER_NAME) {
        None => {
            let item = if inline_parent {
                Item::Value(toml_edit::Value::InlineTable(InlineTable::new()))
            } else {
                Item::Table(Table::new())
            };
            servers.insert(SERVER_NAME, item);
        }
        Some(item) if item.is_table_like() => {
            if is_codex_entry(item.as_table_like(), &url) {
                return Ok(unchanged("codex", path));
            }
        }
        Some(_) => return Err(malformed(path, "mcp_servers.mothtrap is not a table")),
    }
    let Some(entry) = servers.get_mut(SERVER_NAME).and_then(Item::as_table_like_mut) else {
        return Err(malformed(path, "mcp_servers.mothtrap is not a table"));
    };
    entry.clear();
    entry.insert("url", toml_edit::value(url));
    entry.insert("bearer_token_env_var", toml_edit::value(Client::Codex.token_env()));

    save("codex", path, original.is_some(), &document.to_string())
}

/// True when the table has only the URL and an env name of the CLI.
fn is_codex_entry(table: Option<&dyn TableLike>, url: &str) -> bool {
    let Some(table) = table else { return false };
    let text = |key: &str| table.get(key).and_then(Item::as_str);
    let known = [Client::Codex.token_env(), TOKEN_ENV];
    table.len() == 2
        && text("url") == Some(url)
        && text("bearer_token_env_var").is_some_and(|name| known.contains(&name))
}

/// The text of the file, or `None` when it does not exist.
fn read(path: &Path) -> Result<Option<String>, Error> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(file_error(path, "read", &error)),
    }
}

fn unchanged(client: &'static str, path: &Path) -> Written {
    Written {
        client,
        target: path.display().to_string(),
        change: Change::Unchanged,
        backup: None,
        note: None,
        next: None,
    }
}

/// Writes the new text. An old file gets a backup first.
fn save(client: &'static str, path: &Path, existed: bool, text: &str) -> Result<Written, Error> {
    let backup = if existed { Some(backup(path)?) } else { None };
    write_atomic(path, text.as_bytes()).map_err(|error| file_error(path, "write", &error))?;
    Ok(Written {
        client,
        target: path.display().to_string(),
        change: if existed { Change::Updated } else { Change::Created },
        backup,
        note: None,
        next: None,
    })
}

/// Copies the file to `<file>.bak.<unix seconds>`. If that name exists, the
/// CLI adds `-1`, `-2` and more.
fn backup(path: &Path) -> Result<PathBuf, Error> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default();
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    for attempt in 0..100 {
        let suffix = if attempt == 0 {
            seconds.to_string()
        } else {
            format!("{seconds}-{attempt}")
        };
        let candidate = dir.join(format!("{name}.bak.{suffix}"));
        if candidate.exists() {
            continue;
        }
        fs::copy(path, &candidate).map_err(|error| file_error(&candidate, "write the backup", &error))?;
        return Ok(candidate);
    }
    Err(Error::file(
        "config_file_error",
        format!("Cannot find a free backup name for {}.", path.display()),
        "Remove the old backup files next to the config file.",
    ))
}

/// Writes `content` to a temp file in the folder of `path`, then renames it
/// to `path`. The temp file gets the mode of the old file, so a private
/// file stays private.
fn write_atomic(path: &Path, content: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = fs::write(&temp, content)
        .and_then(|()| match fs::metadata(path) {
            Ok(metadata) => fs::set_permissions(&temp, metadata.permissions()),
            Err(_) => Ok(()),
        })
        .and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn malformed(path: &Path, what: &str) -> Error {
    Error::file(
        "malformed_config",
        format!(
            "Cannot read {}: {what}. The CLI did not change the file.",
            path.display()
        ),
        "Correct the file, or move it away. Then run the command again.",
    )
}

fn file_error(path: &Path, verb: &str, error: &std::io::Error) -> Error {
    Error::file(
        "config_file_error",
        format!("Cannot {verb} {} ({error}).", path.display()),
        "Check the path and its permissions.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance() -> Instance {
        Instance::new("https://errors.example.test", None)
    }

    #[test]
    fn codex_keeps_an_inline_table_inline() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("config.toml");
        fs::write(&path, "mcp_servers = { docs = { command = \"docs\" } }\n").expect("write");

        let written = codex(&path, &instance()).expect("codex");

        assert_eq!(written.change, Change::Updated);
        let text = fs::read_to_string(&path).expect("read");
        let parsed: toml::Table = text.parse().expect("valid TOML");
        assert_eq!(
            parsed["mcp_servers"]["mothtrap"]["url"].as_str(),
            Some("https://errors.example.test/mcp")
        );
        assert_eq!(parsed["mcp_servers"]["docs"]["command"].as_str(), Some("docs"));
        assert_eq!(codex(&path, &instance()).expect("codex").change, Change::Unchanged);
    }

    #[test]
    fn codex_replaces_an_old_entry_with_other_keys() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "[mcp_servers.mothtrap]\nurl = \"https://errors.example.test/mcp\"\nbearer_token = \"literal\"\n",
        )
        .expect("write");

        assert_eq!(codex(&path, &instance()).expect("codex").change, Change::Updated);
        let text = fs::read_to_string(&path).expect("read");
        assert!(!text.contains("bearer_token ="), "{text}");
        assert!(
            text.contains("bearer_token_env_var = \"MOTHTRAP_CODEX_TOKEN\""),
            "{text}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_private_file_stays_private() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("mcp.json");
        fs::write(&path, "{}").expect("write");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("chmod");

        cursor(&path, &instance()).expect("cursor");

        let mode = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn an_empty_cursor_file_counts_as_an_empty_object() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("mcp.json");
        fs::write(&path, "\n").expect("write");

        assert_eq!(cursor(&path, &instance()).expect("cursor").change, Change::Updated);
        let config: Value = serde_json::from_str(&fs::read_to_string(&path).expect("read")).expect("JSON");
        assert_eq!(
            config["mcpServers"]["mothtrap"],
            instance().cursor_entry("MOTHTRAP_CURSOR_TOKEN")
        );
    }

    #[test]
    fn a_config_of_an_older_cli_stays() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let toml = dir.path().join("config.toml");
        let old = "[mcp_servers.mothtrap]\nurl = \"https://errors.example.test/mcp\"\nbearer_token_env_var = \"MOTHTRAP_TOKEN\"\n";
        fs::write(&toml, old).expect("write");
        let json = dir.path().join("mcp.json");
        let config = json!({ "mcpServers": { "mothtrap": instance().cursor_entry("MOTHTRAP_TOKEN") } });
        fs::write(&json, config.to_string()).expect("write");

        assert_eq!(codex(&toml, &instance()).expect("codex").change, Change::Unchanged);
        assert_eq!(cursor(&json, &instance()).expect("cursor").change, Change::Unchanged);
        assert_eq!(fs::read_to_string(&toml).expect("read"), old);
    }

    #[test]
    fn an_entry_of_an_unknown_text_has_no_known_scope() {
        assert_eq!(
            Entry::parse("mothtrap: something new"),
            Entry {
                scope: Scope::Other,
                url: None,
                reference: false,
                more: false,
            }
        );
    }
}
