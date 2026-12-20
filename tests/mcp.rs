//! `mothtrap mcp connect`: the MCP config of Claude Code, Codex and Cursor.
//!
//! The files in `tests/fixtures/mcp-connect/` are the text output of the
//! server command `mcp:connect --client=<client>` for
//! `APP_URL=https://errors.example.test`. The client must print the same
//! lines for the same URL.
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
fn all_prints_the_three_clients_with_one_hint_and_one_admin_part() {
    let run = Home::new().run(&["mcp", "connect", "--client", "all"]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);

    // The server output of one client is: the hint (claude and codex only),
    // the lines of the client, a blank line and the admin part (3 lines).
    let parts = |client: &str| -> Vec<String> { fixture(client).lines().map(str::to_owned).collect() };
    let claude = parts("claude");
    let codex = parts("codex");
    let cursor = parts("cursor");
    let without_admin = |lines: &[String]| lines[..lines.len() - 3].to_vec();
    let mut expected = without_admin(&claude);
    expected.push(String::new());
    expected.extend(without_admin(&codex[2..]));
    expected.push(String::new());
    expected.extend(cursor);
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
        "headers": {"Authorization": "Bearer ${env:MOTHTRAP_TOKEN}"},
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
        "[mcp_servers.mothtrap]\nurl = \"https://errors.example.test/mcp\"\nbearer_token_env_var = \"MOTHTRAP_TOKEN\"\n"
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
                ("bearer_token_env_var".to_owned(), toml::Value::from("MOTHTRAP_TOKEN")),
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

/// A fake `claude` binary. `claude mcp get mothtrap` exits 0 after an
/// `add`. Each `add` writes its arguments, one on each line, to
/// `<home>/claude-add-args.log`.
#[cfg(unix)]
fn fake_claude(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;

    let script = r#"#!/bin/sh
case "$2" in
  get)
    if [ -f "$HOME/claude-has-mothtrap" ]; then exit 0; fi
    echo "No MCP server found with name: $3" >&2
    exit 1
    ;;
  add)
    : > "$HOME/claude-has-mothtrap"
    for arg in "$@"; do printf '%s\n' "$arg" >> "$HOME/claude-add-args.log"; done
    exit 0
    ;;
esac
exit 2
"#;
    let path = dir.join("claude");
    fs::write(&path, script).expect("write the fake claude");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod");
}

#[cfg(unix)]
#[test]
fn claude_write_runs_claude_mcp_add_with_the_env_reference() {
    let home = Home::new();
    let bin = TempDir::new().expect("a bin folder");
    fake_claude(bin.path());
    let path = bin.path().display().to_string();

    let run = home
        .cli(&["mcp", "connect", "--client", "claude", "--write"])
        .env("PATH", &path)
        .run_blocking();
    assert_eq!(run.code, Some(0), "{}", run.stdout);

    let args = fs::read_to_string(home.path().join("claude-add-args.log")).expect("claude ran");
    assert_eq!(
        args,
        "mcp\nadd\n--transport\nhttp\nmothtrap\nhttps://errors.example.test/mcp\n--header\nAuthorization: Bearer ${MOTHTRAP_TOKEN}\n"
    );
    let items = written(&run);
    assert_eq!(items[0]["client"], "claude");
    assert_eq!(items[0]["change"], "added");
    home.assert_no_token();

    let second = home
        .cli(&["mcp", "connect", "--client", "claude", "--write"])
        .env("PATH", &path)
        .run_blocking();
    assert_eq!(second.code, Some(0), "{}", second.stdout);
    assert_eq!(written(&second)[0]["change"], "unchanged");
    assert_eq!(
        fs::read_to_string(home.path().join("claude-add-args.log")).expect("read"),
        args,
        "the second run must not call claude mcp add"
    );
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
        "claude mcp add --transport http mothtrap https://errors.example.test/mcp --header 'Authorization: Bearer ${MOTHTRAP_TOKEN}'"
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
