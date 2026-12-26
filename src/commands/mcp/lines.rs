//! The MCP config lines of each client. This is a copy of the server code:
//! `src/services/mcp_connect.rs` gives the values, and the text render of
//! `src/console/mcp_connect.rs` gives the lines. For the same URL, the lines
//! of one client are equal to the text output of the server command
//! `mcp:connect --client=<client>`, with one difference: the hint names the
//! page `/settings/tokens`, which each supported server has. The test
//! fixtures in `tests/fixtures/mcp-connect/` hold that output.
//!
//! The client never has a new token, so each line uses the env reference of
//! the variable of the client ([`Client::token_env`]).

use clap::ValueEnum;
use serde::Serialize;
use serde_json::ser::PrettyFormatter;
use serde_json::{Serializer, Value, json};

/// The name of the MCP server in each client config.
pub const SERVER_NAME: &str = "mothtrap";

/// The env variable of the CLI and of the Claude Code command.
pub const TOKEN_ENV: &str = "MOTHTRAP_TOKEN";

/// The name of the instance-admin MCP server of the server image.
pub const ADMIN_HANDLE: &str = "mothtrap-admin";

/// The container name when `MOTHTRAP_CONTAINER` is not set.
pub const DEFAULT_CONTAINER: &str = "mothtrap";

/// The path that the server prints for the Codex config.
pub const CODEX_PATH: &str = "~/.codex/config.toml";

/// The path that the server prints for the Cursor config.
pub const CURSOR_PATH: &str = "~/.cursor/mcp.json";

/// The place of the token in the printed lines.
const TOKEN_PLACE: &str = "<token>";

/// Why the admin server and the product server must not share a session.
const ADMIN_WARNING: &str = "Do not use mothtrap-admin in a session that has mothtrap. Any person can send an error with a public browser key, and its text can ask the agent to use an admin tool.";

/// A value of `--client`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Client {
    /// Claude Code: the claude mcp add line.
    Claude,
    /// Codex: the codex mcp add line, or the table of ~/.codex/config.toml.
    Codex,
    /// Cursor: the mcpServers entry of ~/.cursor/mcp.json.
    Cursor,
    /// A generic mcpServers object for other clients. --write does not take it.
    Json,
    /// claude, codex and cursor.
    All,
}

impl Client {
    /// The name of the client, as in `--client`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
            Self::Json => "json",
            Self::All => "all",
        }
    }

    /// The env variable that holds the token of the client. Codex and Cursor
    /// read it at each start, so the variable stays in the shell. Their own
    /// names keep that token apart from the token of this CLI.
    pub fn token_env(self) -> &'static str {
        match self {
            Self::Claude | Self::All => TOKEN_ENV,
            Self::Codex => "MOTHTRAP_CODEX_TOKEN",
            Self::Cursor => "MOTHTRAP_CURSOR_TOKEN",
            Self::Json => "MOTHTRAP_AGENT_TOKEN",
        }
    }

    /// Where the client keeps the token.
    fn note(self) -> &'static str {
        match self {
            Self::Claude | Self::All => {
                "Claude Code stores the real token in ~/.claude.json, so you can close the terminal after this step. If Claude Code says that mothtrap already exists, run claude mcp remove --scope user mothtrap first."
            }
            Self::Codex => {
                "Codex stores only the name MOTHTRAP_CODEX_TOKEN in ~/.codex/config.toml. It reads the token at each start, so start it from this terminal or from a new one."
            }
            Self::Cursor => {
                "Cursor stores only the name MOTHTRAP_CURSOR_TOKEN. It reads the token at each start. Close Cursor, then run cursor . in this terminal."
            }
            Self::Json => {
                "If your agent does not read variables in its config, put the token in place of ${MOTHTRAP_AGENT_TOKEN}. Then the file has the real token, so do not commit it."
            }
        }
    }
}

/// The instance that the client configs point to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instance {
    base: String,
    container: String,
}

impl Instance {
    /// `base` is the URL of the instance. `container` is the value of
    /// `MOTHTRAP_CONTAINER`, if it is set.
    pub fn new(base: &str, container: Option<&str>) -> Self {
        let container = container
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(DEFAULT_CONTAINER);
        Self {
            base: base.trim().trim_end_matches('/').to_owned(),
            container: container.to_owned(),
        }
    }

    /// The URL of the product MCP server: `<base>/mcp`.
    pub fn mcp_url(&self) -> String {
        format!("{}/mcp", self.base)
    }

    /// The `claude mcp add` line, as the server prints it. The default scope
    /// of `claude mcp add` is one folder, so the line needs `--scope user`.
    pub fn claude_command(&self) -> String {
        format!(
            "claude mcp add --scope user --transport http {SERVER_NAME} {} --header \"Authorization: Bearer ${{{TOKEN_ENV}}}\"",
            self.mcp_url()
        )
    }

    /// The `claude mcp add` line with the header in single quotes. A shell
    /// does not expand `${MOTHTRAP_TOKEN}` in single quotes, so Claude Code
    /// stores the reference and not the token.
    pub fn claude_command_literal(&self) -> String {
        format!(
            "claude mcp add --scope user --transport http {SERVER_NAME} {} --header 'Authorization: Bearer ${{{TOKEN_ENV}}}'",
            self.mcp_url()
        )
    }

    /// The arguments of `claude` for `--write`. No shell runs them, so the
    /// header keeps `${MOTHTRAP_TOKEN}` as text.
    pub fn claude_args(&self) -> Vec<String> {
        vec![
            "mcp".to_owned(),
            "add".to_owned(),
            "--scope".to_owned(),
            "user".to_owned(),
            "--transport".to_owned(),
            "http".to_owned(),
            SERVER_NAME.to_owned(),
            self.mcp_url(),
            "--header".to_owned(),
            format!("Authorization: Bearer ${{{TOKEN_ENV}}}"),
        ]
    }

    /// The `codex mcp add` line.
    pub fn codex_command(&self) -> String {
        format!(
            "codex mcp add {SERVER_NAME} --url {} --bearer-token-env-var {}",
            self.mcp_url(),
            Client::Codex.token_env()
        )
    }

    /// The `[mcp_servers.mothtrap]` table of `~/.codex/config.toml`.
    pub fn codex_toml(&self) -> String {
        format!(
            "[mcp_servers.{SERVER_NAME}]\nurl = \"{}\"\nbearer_token_env_var = \"{}\"\n",
            self.mcp_url(),
            Client::Codex.token_env()
        )
    }

    /// The `mothtrap` entry of `mcpServers` in `~/.cursor/mcp.json`.
    pub fn cursor_entry(&self, token_env: &str) -> Value {
        json!({
            "url": self.mcp_url(),
            "headers": { "Authorization": format!("Bearer ${{env:{token_env}}}") },
        })
    }

    /// The generic config of `--client json`.
    fn json_config(&self) -> Value {
        json!({ "mcpServers": { SERVER_NAME: {
            "type": "http",
            "url": self.mcp_url(),
            "headers": { "Authorization": format!("Bearer ${{{}}}", Client::Json.token_env()) },
        } } })
    }

    /// The lines of the client. For `all`, the lines of claude, codex and
    /// cursor, with one admin part.
    pub fn lines(&self, client: Client) -> Vec<String> {
        let clients: &[Client] = match client {
            Client::All => &[Client::Claude, Client::Codex, Client::Cursor],
            _ => &[client],
        };
        let mut lines = Vec::new();
        for client in clients {
            lines.extend(self.hint(*client));
            lines.extend(self.body(*client));
            lines.extend([String::new(), format!("# {}", client.note()), String::new()]);
        }
        lines.extend(self.admin());
        lines
    }

    /// Where to get a token, and the line that sets it.
    fn hint(&self, client: Client) -> Vec<String> {
        vec![
            format!(
                "# Set the token first. To make one, open {}/settings/tokens, or run docker exec {} mothtrap mcp:connect --client={} --token=new.",
                self.base,
                self.container,
                client.name()
            ),
            token_line(client),
        ]
    }

    fn body(&self, client: Client) -> Vec<String> {
        let mut lines = Vec::new();
        match client {
            Client::Claude => lines.push(self.claude_command()),
            Client::Codex => {
                lines.push(self.codex_command());
                lines.push(String::new());
                lines.push(format!("# Or add this to {CODEX_PATH}:"));
                lines.extend(self.codex_toml().trim_end().lines().map(str::to_owned));
            }
            Client::Cursor => {
                lines.push(format!("# {CURSOR_PATH}"));
                let config = json!({ "mcpServers": { SERVER_NAME: self.cursor_entry(client.token_env()) } });
                lines.extend(pretty(&config).lines().map(str::to_owned));
            }
            Client::Json => lines.extend(pretty(&self.json_config()).lines().map(str::to_owned)),
            Client::All => {}
        }
        lines
    }

    /// The instance-admin server runs over stdio on the server. The command
    /// starts a session that has only this server.
    fn admin(&self) -> Vec<String> {
        let command = format!(
            "docker exec -i {} mothtrap mcp:start {ADMIN_HANDLE}",
            shell_word(&self.container)
        );
        let config = json!({ "mcpServers": { ADMIN_HANDLE: { "command": "ssh", "args": ["<host>", command] } } });
        vec![
            format!("# {ADMIN_WARNING}"),
            "# This command starts a Claude Code session with only the instance-admin server:".to_owned(),
            format!(
                "claude --strict-mcp-config --mcp-config {}",
                shell_quote(&config.to_string())
            ),
        ]
    }
}

/// The line that sets the token. Claude Code needs it one time. For the other
/// clients, the line also adds the variable to the file that zsh or bash
/// reads at each start.
fn token_line(client: Client) -> String {
    let name = client.token_env();
    let export = format!("export {name}={}", shell_quote(TOKEN_PLACE));
    if matches!(client, Client::Claude | Client::All) {
        return export;
    }
    format!(
        "{export} && printf \"\\nexport {name}='%s'\\n\" \"${name}\" >> \"${{ZSH_VERSION:+${{ZDOTDIR:-$HOME}}/.zshrc}}${{BASH_VERSION:+$HOME/.bashrc}}\""
    )
}

/// JSON with an indent of four spaces, as the server prints it.
fn pretty(value: &Value) -> String {
    let mut bytes = Vec::new();
    let mut serializer = Serializer::with_formatter(&mut bytes, PrettyFormatter::with_indent(b"    "));
    if value.serialize(&mut serializer).is_err() {
        return value.to_string();
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A container name as one shell word, as the server does it. A Docker name
/// has only `[a-zA-Z0-9_.-]`, so it needs quotes only for another value.
fn shell_word(text: &str) -> String {
    let plain = text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    if plain { text.to_owned() } else { shell_quote(text) }
}

/// The text in single quotes for a POSIX shell.
fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_container_of_the_env_goes_into_the_hint_and_the_admin_line() {
        let instance = Instance::new("https://errors.example.test", Some(" mothtrap-dogfood "));
        let lines = instance.lines(Client::Claude);
        assert!(lines[0].contains("run docker exec mothtrap-dogfood mothtrap mcp:connect --client=claude --token=new"));
        assert_eq!(
            lines.last().map(String::as_str),
            Some(
                r#"claude --strict-mcp-config --mcp-config '{"mcpServers":{"mothtrap-admin":{"command":"ssh","args":["<host>","docker exec -i mothtrap-dogfood mothtrap mcp:start mothtrap-admin"]}}}'"#
            )
        );
    }

    #[test]
    fn an_empty_container_name_gives_the_default() {
        assert_eq!(
            Instance::new("https://a.test", Some("  ")),
            Instance::new("https://a.test/", None)
        );
    }

    #[test]
    fn a_container_name_with_a_space_is_quoted_in_the_admin_line() {
        assert_eq!(shell_word("a b"), "'a b'");
        assert_eq!(shell_word("it's"), "'it'\\''s'");
        assert_eq!(shell_word("mothtrap-dogfood"), "mothtrap-dogfood");
    }

    #[test]
    fn the_claude_arguments_keep_the_env_reference_as_text() {
        let instance = Instance::new("https://errors.example.test", None);
        let args = instance.claude_args();
        assert_eq!(
            args.last().map(String::as_str),
            Some("Authorization: Bearer ${MOTHTRAP_TOKEN}")
        );
        assert_eq!(
            instance.claude_command_literal(),
            "claude mcp add --scope user --transport http mothtrap https://errors.example.test/mcp --header 'Authorization: Bearer ${MOTHTRAP_TOKEN}'"
        );
    }
}
