//! `mothtrap mcp connect`: the MCP config of Claude Code, Codex and Cursor.
//!
//! The files in `tests/fixtures/mcp-connect/` hold the commands and the
//! config of the server command `mcp:connect --client=<client>` for
//! `APP_URL=https://errors.example.test`. The client must print the same
//! commands for the same URL.
//!
//! Each test uses a temp home folder. No test writes to the real `~/.claude`,
//! `~/.codex` or `~/.cursor`, and no test runs the real `claude` binary. The
//! Claude Code tests put a fake `claude` script on PATH.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tempfile::TempDir;

use support::{Cli, Run, TOKEN};

const URL: &str = "https://errors.example.test";

fn fixture(client: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/mcp-connect")
        .join(format!("{client}.txt"));
    fs::read_to_string(path).expect("a fixture")
}

/// The lines of `data.lines` as the text that text mode prints.
fn printed(run: &Run) -> String {
    let json = run.json();
    let lines: Vec<&str> = json["data"]["lines"]
        .as_array()
        .unwrap_or_else(|| panic!("data.lines: {}", run.stdout))
        .iter()
        .map(|line| line.as_str().expect("a line"))
        .collect();
    format!("{}\n", lines.join("\n"))
}

/// A temp home folder that two or more runs share.
struct Home {
    dir: TempDir,
}

impl Home {
    fn new() -> Self {
        Self {
            dir: TempDir::new().expect("a temp home"),
        }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn cursor(&self) -> PathBuf {
        self.path().join(".cursor").join("mcp.json")
    }

    fn codex(&self) -> PathBuf {
        self.path().join(".codex").join("config.toml")
    }

    /// Runs the binary with the URL and the token in the env.
    fn run(&self, args: &[&str]) -> Run {
        self.cli(args).run_blocking()
    }

    fn cli(&self, args: &[&str]) -> Cli {
        Cli::new()
            .home_at(self.path())
            .env("MOTHTRAP_URL", URL)
            .env("MOTHTRAP_TOKEN", TOKEN)
            .args(args.iter().copied())
    }

    /// The backup files next to `file`.
    fn backups(file: &Path) -> Vec<PathBuf> {
        let Some(dir) = file.parent() else { return Vec::new() };
        let Ok(entries) = fs::read_dir(dir) else {
            return Vec::new();
        };
        let prefix = format!("{}.bak.", file.file_name().expect("a name").to_string_lossy());
        let mut found: Vec<PathBuf> = entries
            .map(|entry| entry.expect("an entry").path())
            .filter(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with(&prefix))
            })
            .collect();
        found.sort();
        found
    }

    /// The names of the files in the folder of `file`.
    fn names_next_to(file: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(file.parent().expect("a folder"))
            .expect("read the folder")
            .map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// Fails when a file under the home folder holds the token.
    fn assert_no_token(&self) {
        fn walk(dir: &Path) {
            for entry in fs::read_dir(dir).expect("read a folder") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    walk(&path);
                } else {
                    let bytes = fs::read(&path).expect("read a file");
                    let text = String::from_utf8_lossy(&bytes);
                    assert!(!text.contains(TOKEN), "{} holds the token", path.display());
                }
            }
        }
        walk(self.path());
    }
}

fn written(run: &Run) -> Vec<Value> {
    run.json()["data"]["written"].as_array().cloned().unwrap_or_default()
}

#[test]
fn each_client_prints_the_lines_of_the_server_command() {
    for client in ["claude", "codex", "cursor", "json"] {
        let run = Home::new().run(&["mcp", "connect", "--client", client]);
        assert_eq!(run.code, Some(0), "{client}: {}", run.stderr);
        assert_eq!(printed(&run), fixture(client), "{client}");
        let json = run.json();
        assert_eq!(json["command"], "client.mcp.connect");
        assert_eq!(json["data"]["client"], client);
        assert_eq!(json["data"]["written"], json!([]));
    }
}

#[test]
fn the_default_client_is_claude() {
    let run = Home::new().run(&["mcp", "connect"]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(printed(&run), fixture("claude"));
}

#[test]
fn a_trailing_slash_of_the_url_gives_the_same_lines() {
    let run = Home::new()
        .cli(&[
            "mcp",
            "connect",
            "--client",
            "cursor",
            "--url",
            "https://errors.example.test/",
        ])
        .run_blocking();
    assert_eq!(printed(&run), fixture("cursor"));
}

#[test]
fn all_prints_the_three_clients_with_one_admin_part() {
    let run = Home::new().run(&["mcp", "connect", "--client", "all"]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);

    // The server output of one client ends with the admin part (3 lines).
    let mut expected: Vec<String> = Vec::new();
    for client in ["claude", "codex", "cursor"] {
        let lines: Vec<String> = fixture(client).lines().map(str::to_owned).collect();
        let end = if client == "cursor" {
            lines.len()
        } else {
            lines.len() - 3
        };
        expected.extend_from_slice(&lines[..end]);
    }
    assert_eq!(printed(&run), format!("{}\n", expected.join("\n")));
    assert_eq!(run.json()["data"]["client"], "all");
}

#[test]
fn the_output_never_holds_the_token() {
    let run = Home::new().run(&["mcp", "connect", "--client", "all"]);
    assert!(!run.stdout.contains(TOKEN));
    assert!(!run.stderr.contains(TOKEN));
}

#[test]
fn no_url_exits_10_and_writes_nothing() {
    let home = Home::new();
    let run = Cli::new()
        .home_at(home.path())
        .args(["mcp", "connect", "--client", "cursor", "--write"])
        .run_blocking();
    assert_eq!(run.code, Some(10), "{}", run.stdout);
    assert_eq!(run.json()["errors"][0]["code"], "no_url");
    assert!(!home.cursor().exists());
}

#[test]
fn no_token_is_not_an_error() {
    let home = Home::new();
    let run = Cli::new()
        .home_at(home.path())
        .env("MOTHTRAP_URL", URL)
        .args(["mcp", "connect", "--client", "codex"])
        .run_blocking();
    assert_eq!(run.code, Some(0), "{}", run.stdout);
    assert_eq!(printed(&run), fixture("codex"));
}

#[test]
fn write_with_the_json_client_is_a_usage_error() {
    let home = Home::new();
    let run = home.run(&["mcp", "connect", "--client", "json", "--write"]);
    assert_eq!(run.code, Some(2), "{}", run.stdout);
    assert_eq!(run.json()["errors"][0]["code"], "no_write_target");
}

// Cursor

fn cursor_entry() -> Value {
    json!({
        "url": "https://errors.example.test/mcp",
        "headers": {"Authorization": "Bearer ${env:MOTHTRAP_CURSOR_TOKEN}"},
    })
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).expect("read the file")).expect("valid JSON")
}

#[test]
fn cursor_write_creates_a_new_file() {
    let home = Home::new();
    let run = home.run(&["mcp", "connect", "--client", "cursor", "--write"]);
    assert_eq!(run.code, Some(0), "{}", run.stdout);

    assert_eq!(
        read_json(&home.cursor()),
        json!({"mcpServers": {"mothtrap": cursor_entry()}})
    );
    let items = written(&run);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["client"], "cursor");
    assert_eq!(items[0]["target"], home.cursor().display().to_string());
    assert_eq!(items[0]["change"], "created");
    assert_eq!(items[0]["backup"], Value::Null);
    assert_eq!(Home::backups(&home.cursor()), Vec::<PathBuf>::new());
    home.assert_no_token();
}

#[test]
fn cursor_write_keeps_the_other_entries_and_makes_a_backup() {
    let home = Home::new();
    let original = r#"{
  "mcpServers": {
    "github": {"command": "gh-mcp", "args": ["serve"]},
    "mothtrap": {"url": "https://old.example.test/mcp"}
  },
  "theme": "dark"
}
"#;
    fs::create_dir_all(home.cursor().parent().expect("a folder")).expect("mkdir");
    fs::write(home.cursor(), original).expect("write");

    let run = home.run(&["mcp", "connect", "--client", "cursor", "--write"]);
    assert_eq!(run.code, Some(0), "{}", run.stdout);

    let config = read_json(&home.cursor());
    assert_eq!(
        config["mcpServers"]["github"],
        json!({"command": "gh-mcp", "args": ["serve"]})
    );
    assert_eq!(config["mcpServers"]["mothtrap"], cursor_entry());
    assert_eq!(config["theme"], "dark");
    let keys: Vec<&String> = config["mcpServers"].as_object().expect("an object").keys().collect();
    assert_eq!(keys, ["github", "mothtrap"]);

    let backups = Home::backups(&home.cursor());
    assert_eq!(backups.len(), 1);
    assert_eq!(fs::read_to_string(&backups[0]).expect("read"), original);
    let items = written(&run);
    assert_eq!(items[0]["change"], "updated");
    assert_eq!(items[0]["backup"], backups[0].display().to_string());
    home.assert_no_token();
}

#[test]
fn cursor_write_twice_changes_nothing_the_second_time() {
    let home = Home::new();
    fs::create_dir_all(home.cursor().parent().expect("a folder")).expect("mkdir");
    fs::write(home.cursor(), r#"{"mcpServers": {"other": {"url": "https://x.test"}}}"#).expect("write");

    let first = home.run(&["mcp", "connect", "--client", "cursor", "--write"]);
    assert_eq!(written(&first)[0]["change"], "updated");
    let after_first = fs::read(home.cursor()).expect("read");
    let names = Home::names_next_to(&home.cursor());

    let second = home.run(&["mcp", "connect", "--client", "cursor", "--write"]);
    assert_eq!(second.code, Some(0), "{}", second.stdout);
    assert_eq!(written(&second)[0]["change"], "unchanged");
    assert_eq!(written(&second)[0]["backup"], Value::Null);
    assert_eq!(fs::read(home.cursor()).expect("read"), after_first);
    assert_eq!(Home::names_next_to(&home.cursor()), names);
}

#[test]
fn cursor_write_stops_on_malformed_json_and_changes_nothing() {
    for original in ["{\"mcpServers\": {", "[1, 2]", "{\"mcpServers\": []}"] {
        let home = Home::new();
        fs::create_dir_all(home.cursor().parent().expect("a folder")).expect("mkdir");
        fs::write(home.cursor(), original).expect("write");

        let run = home.run(&["mcp", "connect", "--client", "cursor", "--write"]);
        assert_eq!(run.code, Some(40), "{original}: {}", run.stdout);
        let error = &run.json()["errors"][0];
        assert_eq!(error["code"], "malformed_config", "{original}");
        assert!(
            error["message"].as_str().expect("a message").contains("mcp.json"),
            "{error}"
        );
        assert_eq!(fs::read_to_string(home.cursor()).expect("read"), original);
        assert_eq!(Home::names_next_to(&home.cursor()), ["mcp.json"]);
    }
}

// Codex

#[test]
fn codex_write_creates_a_new_file() {
    let home = Home::new();
    let run = home.run(&["mcp", "connect", "--client", "codex", "--write"]);
    assert_eq!(run.code, Some(0), "{}", run.stdout);

    assert_eq!(
        fs::read_to_string(home.codex()).expect("read"),
        "[mcp_servers.mothtrap]\nurl = \"https://errors.example.test/mcp\"\nbearer_token_env_var = \"MOTHTRAP_CODEX_TOKEN\"\n"
    );
    let items = written(&run);
    assert_eq!(items[0]["client"], "codex");
    assert_eq!(items[0]["change"], "created");
    home.assert_no_token();
}

#[test]
fn codex_write_keeps_the_other_entries_and_the_comments() {
    let home = Home::new();
    let original = "# My Codex config\nmodel = \"gpt-5\"\n\n[mcp_servers.docs]\ncommand = \"docs-mcp\" # local\n\n[mcp_servers.mothtrap]\nurl = \"https://old.example.test/mcp\"\n";
    fs::create_dir_all(home.codex().parent().expect("a folder")).expect("mkdir");
    fs::write(home.codex(), original).expect("write");

    let run = home.run(&["mcp", "connect", "--client", "codex", "--write"]);
    assert_eq!(run.code, Some(0), "{}", run.stdout);

    let text = fs::read_to_string(home.codex()).expect("read");
    assert!(text.starts_with("# My Codex config\nmodel = \"gpt-5\"\n"), "{text}");
    assert!(
        text.contains("[mcp_servers.docs]\ncommand = \"docs-mcp\" # local\n"),
        "{text}"
    );
    let parsed: toml::Table = text.parse().expect("valid TOML");
    assert_eq!(
        parsed["mcp_servers"]["mothtrap"],
        toml::Value::Table(
            [
                ("url".to_owned(), toml::Value::from("https://errors.example.test/mcp")),
                (
                    "bearer_token_env_var".to_owned(),
                    toml::Value::from("MOTHTRAP_CODEX_TOKEN")
                ),
            ]
            .into_iter()
            .collect()
        )
    );

    let backups = Home::backups(&home.codex());
    assert_eq!(backups.len(), 1);
    assert_eq!(fs::read_to_string(&backups[0]).expect("read"), original);
    assert_eq!(written(&run)[0]["change"], "updated");
    home.assert_no_token();
}

#[test]
fn codex_write_twice_changes_nothing_the_second_time() {
    let home = Home::new();
    fs::create_dir_all(home.codex().parent().expect("a folder")).expect("mkdir");
    fs::write(home.codex(), "model = \"gpt-5\"\n").expect("write");

    let first = home.run(&["mcp", "connect", "--client", "codex", "--write"]);
    assert_eq!(written(&first)[0]["change"], "updated");
    let after_first = fs::read(home.codex()).expect("read");
    let names = Home::names_next_to(&home.codex());

    let second = home.run(&["mcp", "connect", "--client", "codex", "--write"]);
    assert_eq!(second.code, Some(0), "{}", second.stdout);
    assert_eq!(written(&second)[0]["change"], "unchanged");
    assert_eq!(fs::read(home.codex()).expect("read"), after_first);
    assert_eq!(Home::names_next_to(&home.codex()), names);
}

#[test]
fn codex_write_stops_on_malformed_toml_and_changes_nothing() {
    for original in [
        "[mcp_servers\nurl = 1\n",
        "mcp_servers = 3\n",
        "[mcp_servers]\nmothtrap = \"x\"\n",
    ] {
        let home = Home::new();
        fs::create_dir_all(home.codex().parent().expect("a folder")).expect("mkdir");
        fs::write(home.codex(), original).expect("write");

        let run = home.run(&["mcp", "connect", "--client", "codex", "--write"]);
        assert_eq!(run.code, Some(40), "{original}: {}", run.stdout);
        let error = &run.json()["errors"][0];
        assert_eq!(error["code"], "malformed_config", "{original}");
        assert!(
            error["message"].as_str().expect("a message").contains("config.toml"),
            "{error}"
        );
        assert_eq!(fs::read_to_string(home.codex()).expect("read"), original);
        assert_eq!(Home::names_next_to(&home.codex()), ["config.toml"]);
    }
}

// Claude Code

/// A fake `claude` binary with one entry for each scope. It has the texts of
/// Claude Code 2.1.354. The files `<home>/claude-local` and
/// `<home>/claude-user` are the entries: the URL, then the header. As the
/// real binary, `get` shows only the entry that Claude Code uses, and `add`
/// refuses a second entry in one scope. Each `add` and `remove` goes to
/// `<home>/claude-calls.log`, with one argument on each line.
#[cfg(unix)]
fn fake_claude(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;

    let script = r#"#!/bin/sh
show() {
  { read -r url; read -r header; } < "$HOME/claude-$1"
  printf 'mothtrap:\n  Scope: %s\n  Status: x Failed to connect\n  Type: http\n' "$2"
  printf '  URL: %s\n  Headers:\n    %s\n' "$url" "$header"
  if [ -f "$HOME/claude-extra" ]; then while read -r line; do echo "    $line"; done < "$HOME/claude-extra"; fi
  printf '\nTo remove this server, run: claude mcp remove mothtrap -s %s\n' "$1"
}
if [ "$2" = get ]; then
  if [ -f "$HOME/claude-local" ]; then show local "Local config (private to you in this project)"; exit 0; fi
  if [ -f "$HOME/claude-project" ]; then show project "Project config (shared via .mcp.json)"; exit 0; fi
  if [ -f "$HOME/claude-user" ]; then show user "User config (available in all your projects)"; exit 0; fi
  echo "No MCP server named \"$3\"." >&2
  exit 1
fi
for arg in "$@"; do printf '%s\n' "$arg" >> "$HOME/claude-calls.log"; done
[ "$3" = --scope ] || exit 2
case "$2" in
  add)
    if [ -f "$HOME/claude-$4" ]; then
      echo "MCP server mothtrap already exists in $4 config" >&2
      exit 1
    fi
    printf '%s\n%s\n' "$8" "${10}" > "$HOME/claude-$4"
    ;;
  remove)
    if [ -f "$HOME/claude-remove-fails" ]; then echo "cannot remove" >&2; exit 1; fi
    PATH=/usr/bin:/bin rm "$HOME/claude-$4"
    ;;
esac
"#;
    let path = dir.join("claude");
    fs::write(&path, script).expect("write the fake claude");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod");
}

const MCP_URL: &str = "https://errors.example.test/mcp";
const REFERENCE: &str = "Authorization: Bearer ${MOTHTRAP_TOKEN}";
/// Claude Code shows a stored token as this text.
const STORED_TOKEN: &str = "Authorization: [REDACTED]";
const ADD: &str = "mcp\nadd\n--scope\nuser\n--transport\nhttp\nmothtrap\nhttps://errors.example.test/mcp\n--header\nAuthorization: Bearer ${MOTHTRAP_TOKEN}\n";
const REMOVE_LOCAL: &str = "mcp\nremove\n--scope\nlocal\nmothtrap\n";

/// A home folder with the fake `claude` on PATH.
#[cfg(unix)]
struct Claude {
    home: Home,
    bin: TempDir,
}

#[cfg(unix)]
impl Claude {
    fn new() -> Self {
        let bin = TempDir::new().expect("a bin folder");
        fake_claude(bin.path());
        Self { home: Home::new(), bin }
    }

    fn with(self, scope: &str, url: &str, header: &str) -> Self {
        fs::write(self.file(scope), format!("{url}\n{header}\n")).expect("write an entry");
        self
    }

    fn file(&self, scope: &str) -> PathBuf {
        self.home.path().join(format!("claude-{scope}"))
    }

    fn entry(&self, scope: &str) -> Option<String> {
        fs::read_to_string(self.file(scope)).ok()
    }

    fn calls(&self) -> String {
        fs::read_to_string(self.home.path().join("claude-calls.log")).unwrap_or_default()
    }

    fn write(&self) -> Run {
        self.run(&["mcp", "connect", "--client", "claude", "--write"])
    }

    fn run(&self, args: &[&str]) -> Run {
        self.home
            .cli(args)
            .env("PATH", &self.bin.path().display().to_string())
            .run_blocking()
    }
}

#[cfg(unix)]
#[test]
fn claude_write_adds_the_server_for_all_folders_with_the_env_reference() {
    let claude = Claude::new();
    let run = claude.write();
    assert_eq!(run.code, Some(0), "{}", run.stdout);
    assert_eq!(claude.calls(), ADD);
    let items = written(&run);
    assert_eq!(items[0]["client"], "claude");
    assert_eq!(items[0]["change"], "added");
    assert_eq!(items[0]["note"], Value::Null);
    assert_eq!(items[0]["next"], Value::Null);
    claude.home.assert_no_token();

    let second = claude.write();
    assert_eq!(second.code, Some(0), "{}", second.stdout);
    assert_eq!(written(&second)[0]["change"], "unchanged");
    assert_eq!(claude.calls(), ADD, "the second run must not call claude mcp add");
}

#[cfg(unix)]
#[test]
fn claude_write_moves_the_entry_of_an_old_cli_to_all_folders() {
    let claude = Claude::new().with("local", MCP_URL, REFERENCE);
    let run = claude.write();
    assert_eq!(run.code, Some(0), "{}", run.stdout);
    assert_eq!(claude.calls(), format!("{ADD}{REMOVE_LOCAL}"), "add first, then remove");
    assert_eq!(claude.entry("local"), None);
    let item = &written(&run)[0];
    assert_eq!(item["change"], "added");
    assert_eq!(item["next"], Value::Null);
    assert!(
        item["note"].as_str().expect("a note").contains("only in this folder"),
        "{item}"
    );
}

/// The new entry has only the URL and the token, so the CLI must not remove an
/// entry that has more. The lines are from `claude mcp get` of 2.1.354.
#[cfg(unix)]
#[test]
fn claude_write_keeps_an_entry_that_has_other_settings() {
    for extra in ["X-Proxy: abc", "OAuth: client_id configured", "Timeout: 5000ms"] {
        let claude = Claude::new().with("local", MCP_URL, REFERENCE);
        fs::write(claude.file("extra"), format!("{extra}\n")).expect("write");
        let run = claude.write();
        assert_eq!(run.code, Some(0), "{extra}: {}", run.stdout);
        assert_eq!(claude.calls(), ADD, "{extra}");
        assert!(claude.entry("local").is_some(), "{extra}");
        let item = &written(&run)[0];
        let note = item["note"].as_str().expect("a note");
        assert!(note.contains("It has other settings"), "{note}");
        assert!(!note.contains("abc"), "the value of a header can be a secret: {note}");
        assert_eq!(item["next"], "claude mcp remove --scope local mothtrap");
    }
}

/// The entries of one folder that `--write` does not remove.
#[cfg(unix)]
#[test]
fn claude_write_keeps_an_entry_that_it_cannot_replace_and_gives_the_command() {
    for (scope, url, header, reason) in [
        ("local", MCP_URL, STORED_TOKEN, "It holds its own token"),
        (
            "local",
            "https://other.example.test/mcp",
            REFERENCE,
            "It points to another URL",
        ),
        (
            "local",
            "https://errors.example.test/mcp/old",
            REFERENCE,
            "It points to another URL",
        ),
        ("project", MCP_URL, REFERENCE, ".mcp.json"),
    ] {
        let claude = Claude::new().with(scope, url, header);
        let run = claude.write();
        assert_eq!(run.code, Some(0), "{scope} {url}: {}", run.stdout);
        assert_eq!(claude.calls(), ADD, "{scope} {url}");
        assert_eq!(claude.entry(scope), Some(format!("{url}\n{header}\n")));
        let item = &written(&run)[0];
        assert_eq!(item["change"], "added");
        let note = item["note"].as_str().expect("a note");
        assert!(note.contains("only in this folder"), "{note}");
        assert!(note.contains(reason), "{note}");
        assert!(!note.contains("other.example.test"), "{note}");
        assert_eq!(item["next"], format!("claude mcp remove --scope {scope} mothtrap"));
    }
}

#[cfg(unix)]
#[test]
fn claude_write_keeps_the_local_entry_when_the_user_entry_exists() {
    // `get` does not show the user entry, so its URL is not known.
    let claude =
        Claude::new()
            .with("local", MCP_URL, REFERENCE)
            .with("user", "https://other.example.test/mcp", REFERENCE);
    let run = claude.write();
    assert_eq!(run.code, Some(0), "{}", run.stdout);
    assert_eq!(claude.calls(), ADD);
    let item = &written(&run)[0];
    assert_eq!(item["change"], "unchanged");
    assert!(
        item["note"].as_str().expect("a note").contains("only in this folder"),
        "{item}"
    );
    assert_eq!(item["next"], "claude mcp remove --scope local mothtrap");
}

#[cfg(unix)]
#[test]
fn claude_write_gives_the_command_when_the_remove_fails() {
    let claude = Claude::new().with("local", MCP_URL, REFERENCE);
    fs::write(claude.file("remove-fails"), "").expect("write");
    let run = claude.write();
    assert_eq!(run.code, Some(0), "{}", run.stdout);
    let item = &written(&run)[0];
    assert_eq!(item["change"], "added");
    assert_eq!(item["next"], "claude mcp remove --scope local mothtrap");
}

#[cfg(unix)]
#[test]
fn claude_write_stops_when_the_user_entry_has_another_url() {
    let claude = Claude::new().with("user", "https://other.example.test/mcp", REFERENCE);
    let run = claude.write();
    assert_eq!(run.code, Some(40), "{}", run.stdout);
    let json = run.json();
    let error = &json["errors"][0];
    assert_eq!(error["code"], "claude_other_url");
    assert_eq!(error["next"], "claude mcp remove --scope user mothtrap");
    assert_eq!(claude.calls(), "", "the entry stays");
}

#[cfg(unix)]
#[test]
fn claude_with_no_write_starts_no_claude_command() {
    let claude = Claude::new().with("local", MCP_URL, REFERENCE);
    let run = claude.run(&["mcp", "connect", "--client", "claude"]);
    assert_eq!(run.code, Some(0), "{}", run.stdout);
    assert_eq!(printed(&run), fixture("claude"));
    assert_eq!(claude.calls(), "");
    assert!(claude.entry("local").is_some());
}

#[test]
fn claude_write_with_no_claude_binary_prints_the_line_and_exits_40() {
    let home = Home::new();
    let empty = TempDir::new().expect("an empty bin folder");

    let run = home
        .cli(&["mcp", "connect", "--client", "claude", "--write"])
        .env("PATH", &empty.path().display().to_string())
        .run_blocking();
    assert_eq!(run.code, Some(40), "{}", run.stdout);
    let json = run.json();
    let error = &json["errors"][0];
    assert_eq!(error["code"], "claude_not_found");
    assert_eq!(
        error["next"],
        "claude mcp add --scope user --transport http mothtrap https://errors.example.test/mcp --header 'Authorization: Bearer ${MOTHTRAP_TOKEN}'"
    );
    assert_eq!(printed(&run), fixture("claude"));
}

#[cfg(unix)]
#[test]
fn all_write_changes_the_three_clients_and_no_file_holds_the_token() {
    let home = Home::new();
    let bin = TempDir::new().expect("a bin folder");
    fake_claude(bin.path());

    let run = home
        .cli(&["mcp", "connect", "--client", "all", "--write"])
        .env("PATH", &bin.path().display().to_string())
        .run_blocking();
    assert_eq!(run.code, Some(0), "{}", run.stdout);
    let changes: Vec<(String, String)> = written(&run)
        .iter()
        .map(|item| {
            (
                item["client"].as_str().unwrap_or_default().to_owned(),
                item["change"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        changes,
        [
            ("claude".to_owned(), "added".to_owned()),
            ("codex".to_owned(), "created".to_owned()),
            ("cursor".to_owned(), "created".to_owned()),
        ]
    );
    assert!(home.cursor().exists());
    assert!(home.codex().exists());
    home.assert_no_token();
}

#[test]
fn all_write_with_no_claude_binary_writes_the_files_and_exits_40() {
    let home = Home::new();
    let empty = TempDir::new().expect("an empty bin folder");

    let run = home
        .cli(&["mcp", "connect", "--client", "all", "--write"])
        .env("PATH", &empty.path().display().to_string())
        .run_blocking();
    assert_eq!(run.code, Some(40), "{}", run.stdout);
    let json = run.json();
    assert_eq!(json["errors"][0]["code"], "claude_not_found");
    let clients: Vec<&str> = json["data"]["written"]
        .as_array()
        .expect("written")
        .iter()
        .map(|item| item["client"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(clients, ["codex", "cursor"]);
    home.assert_no_token();
}
