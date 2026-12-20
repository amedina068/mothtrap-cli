//! `mothtrap auth`: store, show and remove the API token of an instance.
//!
//! On server v0.8.0 or later, `auth login` gets a token with the device login
//! (decision D3, server slice S10). On an older server, a person creates a
//! token on the dashboard page `/settings/tokens` (server slice S2). In both
//! cases, `auth login` checks the token with `GET /api/v1/me` and stores it
//! in the user config file with mode 600.

pub mod browser;
pub mod device;
pub mod login;
pub mod logout;
pub mod status;

use serde_json::Value;

use crate::config::Source;
use crate::error::{Error, Kind};
use crate::output;

/// The error of a token that the server rejected (exit 11). `source` names
/// where the token comes from, if the CLI knows it.
pub fn token_rejected(page: &str, source: Option<&Source>) -> Error {
    let message = match source {
        Some(source) => format!("The server rejected the token from {source} (HTTP 401)."),
        None => "The server rejected the token (HTTP 401).".to_owned(),
    };
    Error::new(
        Kind::TokenRejected,
        message,
        format!("Create a new token on {page}. Then run mothtrap auth login --with-token again."),
    )
    .with_next(page)
}

/// The text lines of a `GET /api/v1/me` answer: the user, the
/// organizations, the token and the server.
pub fn identity_lines(me: &Value) -> Vec<String> {
    let user = &me["user"];
    let organizations: Vec<String> = me["organizations"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|organization| {
                    format!(
                        "{} ({}, {})",
                        output::cell(&organization["name"]),
                        output::cell(&organization["slug"]),
                        output::cell(&organization["role"])
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let token = &me["token"];
    let abilities: Vec<String> = token["abilities"]
        .as_array()
        .map(|items| items.iter().map(output::cell).collect())
        .unwrap_or_default();
    let expiry = match &token["expires_at"] {
        Value::Null => "never".to_owned(),
        value => output::cell(value),
    };
    let or_none = |items: Vec<String>| {
        if items.is_empty() {
            "none".to_owned()
        } else {
            items.join(", ")
        }
    };
    vec![
        format!(
            "User: {} <{}> (id {})",
            output::cell(&user["name"]),
            output::cell(&user["email"]),
            output::cell(&user["id"])
        ),
        format!("Organizations: {}", or_none(organizations)),
        format!("Token name: {}", output::cell(&token["name"])),
        format!("Abilities: {}", or_none(abilities)),
        format!("Expires: {expiry}"),
        format!(
            "Server: Mothtrap {}, protocol {}",
            output::cell(&me["server"]["version"]),
            output::cell(&me["server"]["protocol"])
        ),
    ]
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_identity_lines_name_the_user_the_token_and_the_server() {
        let me = json!({
            "user": {"id": 7, "name": "Ana", "email": "ana@example.com"},
            "organizations": [{"id": 1, "name": "Acme", "slug": "acme", "role": "owner"}],
            "token": {"id": 3, "name": "laptop", "abilities": ["issues:read"], "expires_at": null, "last_used_at": null},
            "server": {"version": "0.7.0", "protocol": "1.2"},
        });

        assert_eq!(
            identity_lines(&me),
            [
                "User: Ana <ana@example.com> (id 7)",
                "Organizations: Acme (acme, owner)",
                "Token name: laptop",
                "Abilities: issues:read",
                "Expires: never",
                "Server: Mothtrap 0.7.0, protocol 1.2",
            ]
        );
    }

    #[test]
    fn a_rejected_token_points_to_the_token_page() {
        let error = token_rejected(
            "https://x.example/settings/tokens",
            Some(&Source::Env("MOTHTRAP_TOKEN")),
        );

        assert_eq!(error.exit_code(), 11);
        assert_eq!(error.code(), "token_rejected");
        assert_eq!(error.next(), Some("https://x.example/settings/tokens"));
        assert!(error.message().contains("env MOTHTRAP_TOKEN"), "{}", error.message());
    }
}
