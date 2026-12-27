//! The one error type of the CLI.
//!
//! Each error has a [`Kind`]. The kind gives the exit code of section 3.2 of
//! docs/PLAN.md and the default `code` of the envelope. The ranges of the exit
//! codes never change meaning after v0.1.0.

use std::fmt;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use crate::output::ErrorItem;

/// The command that stores a token. `next` names it when no token exists.
pub const LOGIN_COMMAND: &str = "mothtrap auth login";

/// The text of a file with each character that can hide or move the text of a
/// terminal as an escape, for example `\u{1b}`.
fn visible(text: &str) -> String {
    let hides = |character: char| {
        character.is_control()
            || matches!(character, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    text.chars()
        .map(|character| {
            if hides(character) {
                character.escape_unicode().to_string()
            } else {
                character.to_string()
            }
        })
        .collect()
}

/// The class of a failure. Each kind has one exit code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 1: an unexpected failure.
    Unexpected,
    /// 2: a bad flag, a bad argument or an unknown command.
    Usage,
    /// 3: a conflict with the server state (`409`).
    Conflict,
    /// 10: no URL or no token.
    NoCredentials,
    /// 11: the server rejected the token (`401`).
    TokenRejected,
    /// 12: the token does not have the ability of the route (`403`).
    MissingAbility,
    /// 13: the organization role is too low (`403`).
    RoleTooLow,
    /// 15: a person must act. `next` has a URL or a command.
    PersonMustAct,
    /// 20: the server refused the input (`422`).
    Validation,
    /// 21: the record does not exist (`404`).
    NotFound,
    /// 22: no project found.
    MissingContext,
    /// 23: reserved for a destructive action that needs a confirmation. No
    /// v0.1 command returns it.
    Refused,
    /// 30: a server error (`5xx`).
    Server,
    /// 31: a network, TLS or timeout failure.
    Network,
    /// 32: the rate limit stopped the request after the retries (`429`).
    RateLimited,
    /// 33: the server is too old for the command.
    ServerTooOld,
    /// 40: a local file cannot be read or written.
    LocalFile,
}

impl Kind {
    /// Each kind, in the order of the exit code table.
    pub const ALL: [Self; 17] = [
        Self::Unexpected,
        Self::Usage,
        Self::Conflict,
        Self::NoCredentials,
        Self::TokenRejected,
        Self::MissingAbility,
        Self::RoleTooLow,
        Self::PersonMustAct,
        Self::Validation,
        Self::NotFound,
        Self::MissingContext,
        Self::Refused,
        Self::Server,
        Self::Network,
        Self::RateLimited,
        Self::ServerTooOld,
        Self::LocalFile,
    ];

    /// The exit code of section 3.2 of the plan.
    pub const fn exit_code(self) -> u8 {
        match self {
            Self::Unexpected => 1,
            Self::Usage => 2,
            Self::Conflict => 3,
            Self::NoCredentials => 10,
            Self::TokenRejected => 11,
            Self::MissingAbility => 12,
            Self::RoleTooLow => 13,
            Self::PersonMustAct => 15,
            Self::Validation => 20,
            Self::NotFound => 21,
            Self::MissingContext => 22,
            Self::Refused => 23,
            Self::Server => 30,
            Self::Network => 31,
            Self::RateLimited => 32,
            Self::ServerTooOld => 33,
            Self::LocalFile => 40,
        }
    }

    /// The meaning of the exit code, from the table of section 3.2 of the plan.
    pub const fn meaning(self) -> &'static str {
        match self {
            Self::Unexpected => "Unexpected failure.",
            Self::Usage => "Usage error: a bad flag, an unknown command, or a server command typed on the client.",
            Self::Conflict => "Conflict with the server state.",
            Self::NoCredentials => "No credentials.",
            Self::TokenRejected => "Token rejected (401, expired).",
            Self::MissingAbility => "The token lacks the ability.",
            Self::RoleTooLow => "The organization role is too low.",
            Self::PersonMustAct => "A person must act.",
            Self::Validation => "Validation failed (422).",
            Self::NotFound => "Not found (404).",
            Self::MissingContext => "Missing context: no project found.",
            Self::Refused => "Refused: a destructive action needs a confirmation. No v0.1 command returns this code.",
            Self::Server => "Server error (5xx).",
            Self::Network => "Network, TLS or timeout failure.",
            Self::RateLimited => "Rate limited after the retries.",
            Self::ServerTooOld => "The server is too old for this command.",
            Self::LocalFile => "Local file error.",
        }
    }

    /// What an agent does after this exit code, from section 3.2 of the plan.
    pub const fn action(self) -> &'static str {
        match self {
            Self::Unexpected => "Report the errors to the user.",
            Self::Usage => "Read --help or mothtrap commands --json.",
            Self::Conflict => "Read the error, then decide.",
            Self::NoCredentials => "Run mothtrap auth login.",
            Self::TokenRejected => "Ask the user for a new token.",
            Self::MissingAbility => "Ask for a token with the ability in fix.",
            Self::RoleTooLow => "Tell the user.",
            Self::PersonMustAct => "Show next (a URL or a command) to the user. Stop.",
            Self::Validation => "Fix the arguments from errors.",
            Self::NotFound => "Check the id. Do not list everything.",
            Self::MissingContext => "Pass --project or write .mothtrap.json.",
            Self::Refused => "Ask the user before you run the command again.",
            Self::Server => "Retry once, then report.",
            Self::Network => "Check --url and the proxy.",
            Self::RateLimited => "Wait, then retry.",
            Self::ServerTooOld => "Tell the user the minimum server version.",
            Self::LocalFile => "Check the path in errors.",
        }
    }

    /// The default `code` of the envelope for this kind.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Unexpected => "unexpected_error",
            Self::Usage => "usage_error",
            Self::Conflict => "conflict",
            Self::NoCredentials => "no_credentials",
            Self::TokenRejected => "token_rejected",
            Self::MissingAbility => "missing_ability",
            Self::RoleTooLow => "role_too_low",
            Self::PersonMustAct => "person_must_act",
            Self::Validation => "validation_failed",
            Self::NotFound => "not_found",
            Self::MissingContext => "missing_context",
            Self::Refused => "refused",
            Self::Server => "server_error",
            Self::Network => "network_error",
            Self::RateLimited => "rate_limited",
            Self::ServerTooOld => "server_too_old",
            Self::LocalFile => "file_error",
        }
    }
}

/// A failure of a command, with the text for the user or the agent.
///
/// The text never holds a token. The constructors take only the text that the
/// caller gives, and the HTTP constructors read only the `message` and `errors`
/// fields of a server answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    kind: Kind,
    code: &'static str,
    message: String,
    fix: String,
    next: Option<String>,
    /// More items for `errors`: one item for each field of a `422`, or the
    /// choices of [`Error::with_choices`].
    details: Vec<ErrorItem>,
    /// True when `details` replace the main item (the fields of a `422`).
    /// False when they come after it (the choices).
    details_replace_main: bool,
}

impl Error {
    /// A new error with the default code of `kind`.
    pub fn new(kind: Kind, message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            kind,
            code: kind.code(),
            message: message.into(),
            fix: fix.into(),
            next: None,
            details: Vec::new(),
            details_replace_main: false,
        }
    }

    /// Sets a more specific `code`. The exit code stays the code of the kind.
    #[must_use]
    pub fn with_code(mut self, code: &'static str) -> Self {
        self.code = code;
        self
    }

    /// Sets `next`: the exact command or URL to use next.
    #[must_use]
    pub fn with_next(mut self, next: impl Into<String>) -> Self {
        self.next = Some(next.into());
        self
    }

    /// Adds the choices that the user can take. Each choice is one more item
    /// in `errors`, after the main item, with its own `next`.
    #[must_use]
    pub fn with_choices(mut self, choices: Vec<ErrorItem>) -> Self {
        self.details.extend(choices);
        self
    }

    /// Puts `subject` and a colon before the message of each item, for
    /// example the id of one issue in a batch.
    #[must_use]
    pub fn with_subject(mut self, subject: &str) -> Self {
        self.message = format!("{subject}: {}", self.message);
        if self.details_replace_main {
            for detail in &mut self.details {
                detail.message = format!("{subject}: {}", detail.message);
            }
        }
        self
    }

    /// A usage error (exit 2).
    pub fn usage(code: &'static str, message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self::new(Kind::Usage, message, fix).with_code(code)
    }

    /// A local file error (exit 40).
    pub fn file(code: &'static str, message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self::new(Kind::LocalFile, message, fix).with_code(code)
    }

    /// No API token for the URL (exit 10).
    pub fn no_token(url: &str) -> Self {
        Self::new(
            Kind::NoCredentials,
            format!("No API token for {url}."),
            "Set MOTHTRAP_TOKEN, pass --token, or store a token for this URL.",
        )
        .with_code("no_token")
        .with_next(LOGIN_COMMAND)
    }

    /// No instance URL (exit 10).
    pub fn no_url() -> Self {
        Self::new(
            Kind::NoCredentials,
            "No Mothtrap URL.",
            "Set MOTHTRAP_URL, pass --url, or add \"url\" to .mothtrap.json.",
        )
        .with_code("no_url")
        .with_next(LOGIN_COMMAND)
    }

    /// The URL comes only from the project file, so it gets no token (exit
    /// 10). There is no `next`: a person must read the URL first, and an agent
    /// can run `next` with no question.
    pub fn url_not_confirmed(url: &str, file: &Path) -> Self {
        Self::new(
            Kind::NoCredentials,
            format!(
                "The URL {} comes from {}. A repo can change this file, so your token does not go to this URL.",
                visible(url),
                visible(&file.display().to_string())
            ),
            "Make sure that this is the URL of your instance. Then set MOTHTRAP_URL or pass --url.",
        )
        .with_code("url_not_confirmed")
    }

    /// The rate limit stopped the request (exit 32). `wait` is the last
    /// `Retry-After` value of the server, if it sent one.
    pub fn rate_limited(tries: u32, wait: Option<Duration>) -> Self {
        let fix = match wait {
            Some(wait) => format!("Wait {} seconds, then run the command again.", wait.as_secs()),
            None => "Wait one minute, then run the command again.".to_owned(),
        };
        Self::new(
            Kind::RateLimited,
            format!("The server rate limit stopped the request after {tries} tries (HTTP 429)."),
            fix,
        )
    }

    /// The error for a non-success HTTP answer. `path` is the API path, with no
    /// host. `body` is the answer body.
    pub fn from_status(status: u16, path: &str, body: &[u8]) -> Self {
        let body: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
        let server_message = body
            .get("message")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty());

        match status {
            401 => Self::new(
                Kind::TokenRejected,
                "The server rejected the token (HTTP 401).",
                "Get a new API token on the page API tokens of the dashboard (/settings/tokens). Then set MOTHTRAP_TOKEN, or run mothtrap auth login.",
            )
            .with_next("mothtrap auth status"),
            403 => match server_message.and_then(missing_ability) {
                Some(ability) => Self::new(
                    Kind::MissingAbility,
                    format!("The token does not have the {ability} ability (HTTP 403)."),
                    format!("Use a token with the {ability} ability."),
                ),
                None => Self::new(
                    Kind::RoleTooLow,
                    "Your organization role does not allow this action (HTTP 403).",
                    "Ask an owner or an admin of the organization to do the action.",
                ),
            },
            404 => Self::new(
                Kind::NotFound,
                format!("The server did not find {path} (HTTP 404)."),
                "Check the id in the path. A record of another organization also gives 404.",
            ),
            409 => Self::new(
                Kind::Conflict,
                with_server_text("The change conflicts with the server state (HTTP 409).", server_message),
                "Read the current state of the record, then decide.",
            ),
            413 => Self::new(
                Kind::Validation,
                "The server refused the request because it is too large (HTTP 413).",
                "Send less data in one request. A web server or proxy in front of Mothtrap can have a lower body limit than Mothtrap.",
            )
            .with_code("request_too_large"),
            422 => validation(server_message, body.get("errors")),
            429 => Self::rate_limited(1, None),
            500..=599 => Self::new(
                Kind::Server,
                format!("The server failed with HTTP {status}."),
                "Run the command again one time. If it fails again, give the server log to the administrator.",
            ),
            405 => Self::new(
                Kind::Unexpected,
                format!("The server has no {path} route for this method (HTTP 405)."),
                "Check the method and the path. An older server can lack the route.",
            )
            .with_code("method_not_allowed"),
            300..=399 => Self::new(
                Kind::Network,
                format!("The server sent a redirect (HTTP {status}). The CLI does not follow redirects."),
                "Set --url to the final address of the instance, for example with https.",
            )
            .with_code("redirect"),
            _ => Self::new(
                Kind::Unexpected,
                with_server_text(&format!("The server answered with HTTP {status}."), server_message),
                "Check the method, the path and the data of the request.",
            )
            .with_code("unexpected_status"),
        }
    }

    /// Adds the CLI flag to each field item of a `422`, for example
    /// `commit.sha (--commit): ...`. `flags` maps a server field to its flag.
    /// A field with no flag keeps its item as it is.
    #[must_use]
    pub fn with_field_flags(mut self, flags: &[(&str, &str)]) -> Self {
        if !self.details_replace_main {
            return self;
        }
        for detail in &mut self.details {
            let Some((field, text)) = detail.message.split_once(": ") else {
                continue;
            };
            if let Some((_, flag)) = flags.iter().find(|(name, _)| *name == field) {
                detail.fix = format!("Correct {flag}, then run the command again.");
                detail.message = format!("{field} ({flag}): {text}");
            }
        }
        self
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn exit_code(&self) -> u8 {
        self.kind.exit_code()
    }

    pub fn code(&self) -> &'static str {
        self.code
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn fix(&self) -> &str {
        &self.fix
    }

    pub fn next(&self) -> Option<&str> {
        self.next.as_deref()
    }

    /// The items of `errors` in the envelope. A `422` gives one item for each
    /// field message. Other errors give one item, then one item for each
    /// choice.
    pub fn items(&self) -> Vec<ErrorItem> {
        if self.details_replace_main && !self.details.is_empty() {
            return self.details.clone();
        }
        let mut items = vec![ErrorItem {
            code: self.code.to_owned(),
            message: self.message.clone(),
            fix: self.fix.clone(),
            next: self.next.clone(),
        }];
        items.extend(self.details.iter().cloned());
        items
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

/// The ability in the server text "This token does not have the <ability> ability.".
fn missing_ability(message: &str) -> Option<&str> {
    message
        .strip_prefix("This token does not have the ")?
        .strip_suffix(" ability.")
        .filter(|ability| !ability.is_empty() && !ability.contains(' '))
}

fn with_server_text(text: &str, server_message: Option<&str>) -> String {
    match server_message {
        Some(server_message) => format!("{text} The server said: {server_message}"),
        None => text.to_owned(),
    }
}

/// A `422` error with one item for each field message.
fn validation(server_message: Option<&str>, field_errors: Option<&Value>) -> Error {
    const FIX: &str = "Correct the input, then send the request again.";
    let message = server_message.unwrap_or("The server refused the input (HTTP 422).");
    let mut error = Error::new(Kind::Validation, message, FIX);
    error.details_replace_main = true;

    if let Some(fields) = field_errors.and_then(Value::as_object) {
        for (field, messages) in fields {
            let texts: Vec<&str> = match messages {
                Value::Array(items) => items.iter().filter_map(Value::as_str).collect(),
                Value::String(text) => vec![text.as_str()],
                _ => Vec::new(),
            };
            for text in texts {
                error.details.push(ErrorItem {
                    code: Kind::Validation.code().to_owned(),
                    message: format!("{field}: {text}"),
                    fix: FIX.to_owned(),
                    next: None,
                });
            }
        }
    }
    error
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exit_codes_match_the_plan() {
        let codes: Vec<u8> = Kind::ALL.iter().map(|kind| kind.exit_code()).collect();

        assert_eq!(codes, [1, 2, 3, 10, 11, 12, 13, 15, 20, 21, 22, 23, 30, 31, 32, 33, 40]);
    }

    #[test]
    fn each_status_maps_to_its_kind() {
        let cases = [
            (401, r#"{"message":"Unauthenticated."}"#, Kind::TokenRejected),
            (
                403,
                r#"{"message":"This token does not have the issues:write ability."}"#,
                Kind::MissingAbility,
            ),
            (403, r#"{"message":"This action is unauthorized."}"#, Kind::RoleTooLow),
            (403, "", Kind::RoleTooLow),
            (404, "", Kind::NotFound),
            (409, "", Kind::Conflict),
            (413, "<html>413 Request Entity Too Large</html>", Kind::Validation),
            (422, r#"{"message":"Bad.","errors":{"a":["Bad."]}}"#, Kind::Validation),
            (429, "", Kind::RateLimited),
            (500, "", Kind::Server),
            (502, "<html>Bad Gateway</html>", Kind::Server),
            (301, "", Kind::Network),
            (400, "", Kind::Unexpected),
            (405, "", Kind::Unexpected),
            (406, "", Kind::Unexpected),
        ];

        for (status, body, kind) in cases {
            assert_eq!(
                Error::from_status(status, "/x", body.as_bytes()).kind(),
                kind,
                "HTTP {status}"
            );
        }
    }

    #[test]
    fn a_403_names_the_ability() {
        let error = Error::from_status(
            403,
            "/issues/1",
            br#"{"message":"This token does not have the issues:write ability."}"#,
        );

        assert_eq!(error.fix(), "Use a token with the issues:write ability.");
    }

    #[test]
    fn a_422_gives_one_item_for_each_field_message() {
        let error = Error::from_status(
            422,
            "/projects",
            br#"{"message":"Bad.","errors":{"name":["Too long.","Taken."],"slug":"Bad slug."}}"#,
        );

        let messages: Vec<String> = error.items().into_iter().map(|item| item.message).collect();
        assert_eq!(messages, ["name: Too long.", "name: Taken.", "slug: Bad slug."]);
    }

    #[test]
    fn the_field_flags_go_into_the_items_of_a_422() {
        let error = Error::from_status(
            422,
            "/x",
            br#"{"message":"Bad.","errors":{"environment":["Too long."],"version":["Bad."]}}"#,
        )
        .with_field_flags(&[("environment", "--env")]);

        let items = error.items();
        assert_eq!(items[0].message, "environment (--env): Too long.");
        assert_eq!(items[0].fix, "Correct --env, then run the command again.");
        assert_eq!(items[1].message, "version: Bad.");
    }

    #[test]
    fn a_subject_goes_before_each_message() {
        let validation = Error::from_status(
            422,
            "/issues/13",
            br#"{"message":"Bad.","errors":{"in_release":["Too long."]}}"#,
        )
        .with_subject("MOTH-13");
        let other = Error::from_status(500, "/issues/13", b"").with_subject("MOTH-13");

        let messages: Vec<String> = validation.items().into_iter().map(|item| item.message).collect();
        assert_eq!(messages, ["MOTH-13: in_release: Too long."]);
        assert_eq!(other.message(), "MOTH-13: The server failed with HTTP 500.");
    }

    #[test]
    fn no_token_points_to_the_login_command() {
        let error = Error::no_token("https://errors.example.com");

        assert_eq!(error.exit_code(), 10);
        assert_eq!(error.next(), Some(LOGIN_COMMAND));
    }

    #[test]
    fn rate_limited_names_the_wait() {
        let error = Error::rate_limited(3, Some(Duration::from_secs(42)));

        assert_eq!(error.exit_code(), 32);
        assert!(error.fix().contains("42 seconds"), "{}", error.fix());
    }
}
