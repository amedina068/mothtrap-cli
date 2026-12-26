//! `mothtrap auth login [--url <URL>] [--with-token | --device]`: get an API
//! token, check it with `GET /api/v1/me`, then store the URL and the token in
//! the user config file with mode 600.
//!
//! - `--with-token` reads the token from the standard input. The CLI removes
//!   the spaces and the line breaks around it.
//! - If stdin is a terminal and prompts are on, the CLI uses the device login
//!   on server v0.8.0 or later (see [`super::device`]). On an older server,
//!   it shows the URL of the token page and reads the token with no echo.
//!   Section 3.1 of the plan allows this prompt.
//! - `--device` uses the device login also with no terminal. It needs no
//!   prompt. On a server older than v0.8.0, it stops with exit 33.
//! - With no token and no prompt, the CLI stops with exit 15 and the token
//!   page in `next` (decision D3 and section 3.1 of the plan).
//! - The CLI stores the token only after the server accepts it. A rejected
//!   token (exit 11) and a server older than v0.7.0 (exit 33) store nothing.

use std::io::{self, IsTerminal, Read};

use clap::Args;
use serde_json::{Value, json};

use super::device::{self, DeviceLogin};
use crate::client::{self, Client};
use crate::commands::me::{self, MIN_SERVER_VERSION};
use crate::commands::{Context, Reply};
use crate::config::{self, Secret, UserConfig};
use crate::error::{Error, Kind};
use crate::output;
use crate::registry::Meta;

/// The registry entry of `mothtrap auth login`.
pub const META: Meta = Meta {
    path: &["auth", "login"],
    examples: &[
        "mothtrap auth login --url https://errors.example.com",
        "echo \"$MOTHTRAP_TOKEN\" | mothtrap auth login --url https://errors.example.com --with-token",
        "mothtrap auth login --url https://errors.example.com --device --no-browser",
        "mothtrap auth login --with-token < token.txt",
    ],
    endpoint: Some(
        "GET /api/v1/me (server v0.7.0), with any product ability. The device login (server v0.8.0) sends POST /api/v1/auth/device and POST /api/v1/auth/token with no token. The token page is <url>/settings/tokens.",
    ),
    ability: None,
    data: "{url, config_file, user{id, name, email}, organizations[{id, name, slug, role}], token{id, name, abilities, expires_at, last_used_at}, server{version, protocol}}",
    exit_codes: &[
        Kind::Unexpected,
        Kind::Usage,
        Kind::TokenRejected,
        Kind::MissingAbility,
        Kind::PersonMustAct,
        Kind::Server,
        Kind::Network,
        Kind::RateLimited,
        Kind::ServerTooOld,
        Kind::LocalFile,
    ],
    writes: true,
    needs_person: true,
};

/// The arguments of `mothtrap auth login`.
#[derive(Debug, Clone, Args)]
pub struct LoginArgs {
    /// Read the token from the standard input and store it, for example: echo "$TOKEN" | mothtrap auth login --with-token
    #[arg(long, conflicts_with_all = ["device", "no_browser", "name", "abilities"])]
    pub with_token: bool,

    /// Use the device login, also with no terminal: approve the login in a browser. It needs server v0.8.0 or later.
    #[arg(long)]
    pub device: bool,

    /// Do not open a browser for the device login. The CLI shows the page and the code on stderr.
    #[arg(long)]
    pub no_browser: bool,

    /// The name of the token of the device login. The default is "mothtrap-cli on <host name>".
    #[arg(long, value_name = "NAME")]
    pub name: Option<String>,

    /// The abilities of the token of the device login, comma-separated. The default is each product ability but issues:delete.
    #[arg(long, value_name = "ABILITY,...", value_delimiter = ',')]
    pub abilities: Vec<String>,
}

/// How `auth login` gets the token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Start {
    /// From stdin or the prompt, as in v0.1.
    Token,
    /// The device login, or exit 33 on an older server.
    Device,
    /// The device login on server v0.8.0 or later, else the prompt.
    DeviceOrPrompt,
}

/// The way to get the token. The device login starts on its own only when a
/// person is at the terminal. With no terminal, the plan wants exit 15, so
/// only `--device` starts it.
fn start_of(args: &LoginArgs, stdin_is_terminal: bool, can_prompt: bool) -> Start {
    if args.device {
        Start::Device
    } else if !args.with_token && stdin_is_terminal && can_prompt {
        Start::DeviceOrPrompt
    } else {
        Start::Token
    }
}

/// Runs the command. The data is `{url, config_file, user, organizations, token, server}`.
pub async fn run(args: &LoginArgs, context: &Context) -> Result<Reply, Error> {
    if context.flags.token.is_some() {
        return Err(Error::usage(
            "token_flag_not_allowed",
            "auth login does not take --token, because other users can see a flag in the process list.",
            "Send the token on the standard input, for example: echo \"$TOKEN\" | mothtrap auth login --with-token",
        ));
    }
    let settings = context.settings()?;
    let Some(url) = settings.url.as_ref() else {
        return Err(Error::usage(
            "no_url",
            "No Mothtrap URL.",
            "Give the URL of the instance, for example: mothtrap auth login --url https://errors.example.com --with-token",
        ));
    };
    // The new login also confirms its URL for the next commands, so a project
    // file must not give it.
    settings.confirmed_url()?;
    let base = client::base_url(&url.value)?;
    let page = me::token_page(&base);
    let messages = context.output.messages();
    if client::is_plain_http_remote(&base) {
        messages.warn(&format!(
            "{base} uses http. The token goes over the network as plain text. Use https if the instance has it."
        ));
    }

    let start = start_of(args, io::stdin().is_terminal(), context.output.can_prompt());
    let anonymous = match start {
        Start::Token => None,
        Start::Device | Start::DeviceOrPrompt => Some(Client::anonymous(&base, messages)?),
    };
    let use_device = match (&anonymous, start) {
        (Some(_), Start::Device) => true,
        (Some(client), Start::DeviceOrPrompt) => device::available(client).await?,
        _ => false,
    };
    let token = match anonymous.filter(|_| use_device) {
        Some(client) => {
            let mut rerun = format!("mothtrap auth login --url {base}");
            if args.device {
                rerun.push_str(" --device");
            }
            let login = DeviceLogin {
                client_name: args.name.clone().unwrap_or_else(device::default_client_name),
                abilities: abilities(&args.abilities),
                no_browser: args.no_browser,
                rerun,
                token_page: page.clone(),
            };
            device::run(&client, &login, &context.output).await?
        }
        None => read_token(args, context, &base, &page)?,
    };
    let client = Client::new(&base, token.clone(), messages)?;
    let fix = format!(
        "Update the server to {MIN_SERVER_VERSION} or later. Until then, set MOTHTRAP_URL and MOTHTRAP_TOKEN in the env."
    );
    let me = me::fetch(&client, "auth login", &fix)
        .await
        .map_err(|error| match error.kind() {
            Kind::TokenRejected => super::token_rejected(&page, None),
            _ => error,
        })?;

    let path = config::user_config_path().ok_or_else(|| {
        Error::file(
            "no_config_dir",
            "The CLI cannot find the folder of the user config file. HOME, XDG_CONFIG_HOME and APPDATA are not set.",
            "Set HOME (or APPDATA on Windows), or use MOTHTRAP_URL and MOTHTRAP_TOKEN in the env.",
        )
    })?;
    if let Ok(Some(old)) = UserConfig::load(&path)
        && old.token.is_some()
        && let Some(old_url) = old.url.as_deref().filter(|old_url| *old_url != base)
    {
        messages.info(&format!(
            "The config file had a token for {old_url}. The new token replaces it."
        ));
    }
    UserConfig {
        url: Some(base.clone()),
        token: Some(token),
    }
    .save(&path)?;
    if std::env::var("MOTHTRAP_TOKEN").is_ok_and(|value| !value.trim().is_empty()) {
        messages.warn(
            "MOTHTRAP_TOKEN is set. The CLI uses it before the stored token. Remove it from the env to use the stored token.",
        );
    }

    skills_hint(messages);

    let data = json!({
        "url": base,
        "config_file": path.display().to_string(),
        "user": me.data["user"],
        "organizations": me.data.get("organizations").cloned().unwrap_or_else(|| json!([])),
        "token": me.data["token"],
        "server": me.data["server"],
    });
    let text = text(&data);
    Ok(Reply::Text { data, text })
}

/// The abilities of `--abilities`, with no spaces around them. No abilities
/// gives `None`, so the server gives its default: each product ability but `issues:delete`.
fn abilities(values: &[String]) -> Option<Vec<String>> {
    let abilities: Vec<String> = values
        .iter()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .collect();
    (!abilities.is_empty()).then_some(abilities)
}

/// The hint of decision D6 on stderr, when the skills of this version are
/// not installed. The CLI never installs them on its own.
fn skills_hint(messages: output::Messages) {
    let current = crate::commands::skills::status::summary()
        .is_ok_and(|summary| summary.state == crate::commands::skills::status::Overall::Current);
    if !current {
        messages.info("Hint: run mothtrap skills install to give Claude Code, Codex and Cursor the Mothtrap skills.");
    }
}

/// The token from stdin or from the prompt. With no token and no prompt, the
/// error has exit 15.
fn read_token(args: &LoginArgs, context: &Context, base: &str, page: &str) -> Result<Secret, Error> {
    let stdin = io::stdin();
    let text = if stdin.is_terminal() {
        if !context.output.can_prompt() {
            return Err(person_must_act(base, page));
        }
        context.output.messages().info(&format!(
            "Create an API token on {page}. Then paste it here. The terminal does not show the token."
        ));
        rpassword::prompt_password("Token: ").map_err(|error| {
            Error::file(
                "terminal_error",
                format!("Cannot read the token from the terminal ({error})."),
                "Send the token on the standard input with --with-token.",
            )
        })?
    } else if args.with_token {
        let mut text = String::new();
        stdin.lock().read_to_string(&mut text).map_err(|error| {
            Error::file(
                "file_error",
                format!("Cannot read the token from the standard input ({error})."),
                "Send the token as UTF-8 text on the standard input.",
            )
        })?;
        text
    } else {
        return Err(person_must_act(base, page));
    };
    parse_token(&text)?.ok_or_else(|| person_must_act(base, page))
}

/// The token in `text`, with no spaces and no line breaks around it. Empty
/// text gives `None`.
fn parse_token(text: &str) -> Result<Option<Secret>, Error> {
    let token = text.trim();
    if token.is_empty() {
        return Ok(None);
    }
    if token.chars().any(char::is_whitespace) {
        return Err(Error::usage(
            "invalid_token_input",
            "The text on the standard input has a space or a line break inside the token.",
            "Send only the token, on one line.",
        ));
    }
    Ok(Some(Secret::new(token)))
}

/// The error when the CLI has no token and cannot ask a person (exit 15).
fn person_must_act(base: &str, page: &str) -> Error {
    Error::new(
        Kind::PersonMustAct,
        "No API token. A person must create a token on the dashboard.",
        format!(
            "Create a token on {page}. Then send it on the standard input: echo \"$TOKEN\" | mothtrap auth login --url {base} --with-token. On server v0.8.0 or later, a person can also run mothtrap auth login --url {base} --device and approve the login in a browser."
        ),
    )
    .with_next(page)
}

fn text(data: &Value) -> String {
    let mut lines = vec![format!("The token works on {}.", output::cell(&data["url"]))];
    lines.extend(super::identity_lines(data));
    lines.push(format!(
        "Stored the URL and the token in {} (mode 600).",
        output::cell(&data["config_file"])
    ));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_loses_the_spaces_and_line_breaks_around_it() {
        let token = parse_token("  7|abc\r\n\n").expect("valid").expect("a token");

        assert_eq!(token.expose(), "7|abc");
        assert_eq!(parse_token(" \n").expect("valid"), None);
    }

    #[test]
    fn a_space_inside_the_token_is_a_usage_error() {
        let error = parse_token("7|abc def\n").expect_err("two words");

        assert_eq!(error.exit_code(), 2);
        assert!(!error.message().contains("abc"), "{}", error.message());
    }

    fn args(with_token: bool, device: bool) -> LoginArgs {
        LoginArgs {
            with_token,
            device,
            no_browser: false,
            name: None,
            abilities: Vec::new(),
        }
    }

    #[test]
    fn the_device_login_starts_on_its_own_only_with_a_person_at_the_terminal() {
        assert_eq!(start_of(&args(false, false), true, true), Start::DeviceOrPrompt);
        assert_eq!(
            start_of(&args(false, false), true, false),
            Start::Token,
            "--no-input or CI"
        );
        assert_eq!(start_of(&args(false, false), false, false), Start::Token, "no terminal");
        assert_eq!(
            start_of(&args(true, false), true, true),
            Start::Token,
            "--with-token prompts"
        );
        assert_eq!(start_of(&args(false, true), false, false), Start::Device);
        assert_eq!(start_of(&args(false, true), true, true), Start::Device);
    }

    #[test]
    fn the_abilities_lose_the_spaces_and_the_empty_items() {
        let values = [" issues:read".to_owned(), String::new(), "issues:write ".to_owned()];

        assert_eq!(
            abilities(&values),
            Some(vec!["issues:read".to_owned(), "issues:write".to_owned()])
        );
        assert_eq!(abilities(&[" ".to_owned()]), None);
        assert_eq!(abilities(&[]), None);
    }

    #[test]
    fn no_token_points_to_the_token_page() {
        let error = person_must_act("https://x.example", "https://x.example/settings/tokens");

        assert_eq!(error.exit_code(), 15);
        assert_eq!(error.next(), Some("https://x.example/settings/tokens"));
        assert!(error.fix().contains("--with-token"), "{}", error.fix());
        assert!(error.fix().contains("--device"), "{}", error.fix());
    }
}
