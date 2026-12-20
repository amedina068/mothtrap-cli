//! The MCP config lines of each client. This is a copy of the server code:
//! `src/services/mcp_connect.rs` gives the values, and the text render of
//! `src/console/mcp_connect.rs` gives the lines. For the same URL, the lines
//! of one client are equal to the text output of the server command
//! `mcp:connect --client=<client>`. The test fixtures in
//! `tests/fixtures/mcp-connect/` hold that output.
//!
//! The client never has a new token, so each line uses the env reference of
//! `MOTHTRAP_TOKEN`.

use clap::ValueEnum;
use serde::Serialize;
use serde_json::ser::PrettyFormatter;
use serde_json::{Serializer, Value, json};

/// The name of the MCP server in each client config.
pub const SERVER_NAME: &str = "mothtrap";

/// The env variable that holds the token. The configs hold only this name.
pub const TOKEN_ENV: &str = "MOTHTRAP_TOKEN";

/// The name of the instance-admin MCP server of the server image.
pub const ADMIN_HANDLE: &str = "mothtrap-admin";

/// The container name when `MOTHTRAP_CONTAINER` is not set.
pub const DEFAULT_CONTAINER: &str = "mothtrap";

/// The path that the server prints for the Codex config.
pub const CODEX_PATH: &str = "~/.codex/config.toml";

/// The path that the server prints for the Cursor config.
pub const CURSOR_PATH: &str = "~/.cursor/mcp.json";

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

    /// The `claude mcp add` line, as the server prints it.
    pub fn claude_command(&self) -> String {
        format!(
            "claude mcp add --transport http {SERVER_NAME} {} --header \"Authorization: Bearer ${{{TOKEN_ENV}}}\"",
            self.mcp_url()
        )
    }

    /// The `claude mcp add` line with the header in single quotes. A shell
    /// does not expand `${MOTHTRAP_TOKEN}` in single quotes, so Claude Code
    /// stores the reference and not the token.
    pub fn claude_command_literal(&self) -> String {
        format!(
            "claude mcp add --transport http {SERVER_NAME} {} --header 'Authorization: Bearer ${{{TOKEN_ENV}}}'",
            self.mcp_url()
        )
    }

    /// The arguments of `claude` for `--write`. No shell runs them, so the
    /// header keeps `${MOTHTRAP_TOKEN}` as text.
    pub fn claude_args(&self) -> Vec<String> {
        vec![
            "mcp".to_owned(),
            "add".to_owned(),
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
            "codex mcp add {SERVER_NAME} --url {} --bearer-token-env-var {TOKEN_ENV}",
            self.mcp_url()
        )
    }

    /// The `[mcp_servers.mothtrap]` table of `~/.codex/config.toml`.
    pub fn codex_toml(&self) -> String {
        format!(
            "[mcp_servers.{SERVER_NAME}]\nurl = \"{}\"\nbearer_token_env_var = \"{TOKEN_ENV}\"\n",
            self.mcp_url()
        )
    }

    /// The `mothtrap` entry of `mcpServers` in `~/.cursor/mcp.json`.
    pub fn cursor_entry(&self) -> Value {
        json!({
            "url": self.mcp_url(),
            "headers": { "Authorization": format!("Bearer ${{env:{TOKEN_ENV}}}") },
        })
    }

    /// The generic config of `--client json`.
    fn json_config(&self) -> Value {
        json!({ "mcpServers": { SERVER_NAME: {
            "type": "http",
            "url": self.mcp_url(),
            "headers": { "Authorization": format!("Bearer ${{{TOKEN_ENV}}}") },
        } } })
    }

    /// The lines of the client. For `all`, the lines of claude, codex and
    /// cursor, with one token hint and one admin part.
    pub fn lines(&self, client: Client) -> Vec<String> {
        let mut lines = Vec::new();
        match client {
            Client::All => {
                lines.extend(self.hint());
                lines.extend(self.body(Client::Claude));
                lines.push(String::new());
                lines.extend(self.body(Client::Codex));
                lines.push(String::new());
                lines.extend(self.body(Client::Cursor));
            }
            Client::Claude | Client::Codex => {
                lines.extend(self.hint());
                lines.extend(self.body(client));
            }
            Client::Cursor | Client::Json => lines.extend(self.body(client)),
        }
        lines.extend(self.admin());
        lines
    }

    /// The server prints this hint for claude and codex when it did not
    /// make a token.
    fn hint(&self) -> Vec<String> {
        vec![
            format!(
                "# Set the token first. Create one on {}/settings/tokens, or run docker exec {} mothtrap token:create --name=agent.",
                self.base, self.container
            ),
            format!("export {TOKEN_ENV}=<token>"),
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
                let config = json!({ "mcpServers": { SERVER_NAME: self.cursor_entry() } });
                lines.extend(pretty(&config).lines().map(str::to_owned));
            }
            Client::Json => lines.extend(pretty(&self.json_config()).lines().map(str::to_owned)),
            Client::All => {}
        }
        lines
    }

    /// The instance-admin server runs over stdio on the server.
    fn admin(&self) -> Vec<String> {
        vec![
            String::new(),
            "# The instance-admin server runs over stdio on the server:".to_owned(),
            format!(
                "claude mcp add {ADMIN_HANDLE} -- ssh <host> docker exec -i {} mothtrap mcp:start {ADMIN_HANDLE}",
                shell_word(&self.container)
            ),
        ]
    }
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
    if plain {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_container_of_the_env_goes_into_the_hint_and_the_admin_line() {
        let instance = Instance::new("https://errors.example.test", Some(" mothtrap-dogfood "));
        let lines = instance.lines(Client::Claude);
        assert!(lines[0].contains("run docker exec mothtrap-dogfood mothtrap token:create"));
        assert_eq!(
            lines.last().map(String::as_str),
            Some(
                "claude mcp add mothtrap-admin -- ssh <host> docker exec -i mothtrap-dogfood mothtrap mcp:start mothtrap-admin"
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
            "claude mcp add --transport http mothtrap https://errors.example.test/mcp --header 'Authorization: Bearer ${MOTHTRAP_TOKEN}'"
        );
    }
}
