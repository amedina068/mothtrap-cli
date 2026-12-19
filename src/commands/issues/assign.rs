//! `mothtrap issues assign <ID>... --to <USER_ID|me|none>`: set or remove
//! the assignee of issues.
//!
//! - A user id sets that user. The user must be a member of the
//!   organization of the project, or the server answers 422.
//! - `none` removes the assignee.
//! - `me` is the user of the token. The CLI reads the id from
//!   `GET /api/v1/me`, which server v0.7.0 adds. An older server answers 404,
//!   and the CLI stops with exit 33 before it changes an issue.
//! - The REST API takes no email. Server slice S5 adds it. Until then an
//!   email stops the command with exit 2.

use clap::Args;
use reqwest::Method;
use serde_json::{Value, json};

use super::change::{self, Change};
use super::{WRITE_ABILITY, one_line, parse_ids};
use crate::client::Client;
use crate::commands::{Context, Reply};
use crate::error::{Error, Kind};
use crate::output;
use crate::registry::Meta;

/// The first server version with `GET /api/v1/me`.
pub const ME_SERVER_VERSION: &str = "v0.7.0";

/// The registry entry of `mothtrap issues assign`.
pub const META: Meta = Meta {
    path: &["issues", "assign"],
    examples: &[
        "mothtrap issues assign MOTH-123 --to 4",
        "mothtrap issues assign MOTH-123 MOTH-124 --to me",
        "mothtrap issues assign 41 --to none",
    ],
    endpoint: Some(
        "PATCH /api/v1/issues/{issue} with {assignee_id}, one request for each id. --to me first reads GET /api/v1/me (server v0.7.0).",
    ),
    ability: Some(WRITE_ABILITY),
    data: "{items[{id, short_id, ok, assignee{id, name}} | {id, ok, error}]}",
    exit_codes: &[
        Kind::Unexpected,
        Kind::Usage,
        Kind::NoCredentials,
        Kind::TokenRejected,
        Kind::MissingAbility,
        Kind::RoleTooLow,
        Kind::Validation,
        Kind::NotFound,
        Kind::Server,
        Kind::Network,
        Kind::RateLimited,
        Kind::ServerTooOld,
        Kind::LocalFile,
    ],
    writes: true,
    needs_person: false,
};

/// The arguments of `mothtrap issues assign`.
#[derive(Debug, Clone, Args)]
pub struct AssignArgs {
    /// The id or the short id of each issue, for example 123 or MOTH-123.
    #[arg(value_name = "ID|SHORT-ID", required = true, num_args = 1..)]
    pub ids: Vec<String>,

    /// The new assignee: a user id, me (the user of the token, server v0.7.0 or later), or none to remove the assignee.
    #[arg(long, value_name = "USER_ID|me|none", required = true)]
    pub to: String,
}

/// The value of `--to`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Assignee {
    User(u64),
    Me,
    Nobody,
}

/// Runs the command. The data is `{items}`.
pub async fn run(args: &AssignArgs, context: &Context) -> Result<Reply, Error> {
    let ids = parse_ids(&args.ids)?;
    let assignee = parse_assignee(&args.to)?;
    let client = context.client()?;
    let user_id = match assignee {
        Assignee::User(id) => Some(id),
        Assignee::Me => Some(current_user_id(&client).await?),
        Assignee::Nobody => None,
    };
    let change = Change {
        body: json!({ "assignee_id": user_id }),
        fields: &["assignee"],
        describe,
    };
    change::run(&client, &ids, &change, context).await
}

fn parse_assignee(text: &str) -> Result<Assignee, Error> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("me") {
        return Ok(Assignee::Me);
    }
    if text.eq_ignore_ascii_case("none") {
        return Ok(Assignee::Nobody);
    }
    if text.contains('@') {
        return Err(Error::usage(
            "assign_by_email_not_supported",
            format!(
                "The API of the server does not take an email ({}). Assign by email needs a later server version.",
                one_line(text)
            ),
            "Give the user id with --to <USER_ID>, or use --to me for the user of the token.",
        ));
    }
    match text.parse::<u64>() {
        Ok(id) if id > 0 && text.bytes().all(|byte| byte.is_ascii_digit()) => Ok(Assignee::User(id)),
        _ => Err(Error::usage(
            "invalid_assignee",
            format!("{} is not a user id, me or none.", one_line(text)),
            "Give --to <USER_ID>, --to me or --to none.",
        )),
    }
}

/// The id of the user of the token, from `GET /api/v1/me`.
async fn current_user_id(client: &Client) -> Result<u64, Error> {
    let body = client
        .send(Method::GET, "/me", None)
        .await
        .map_err(|error| match error.kind() {
            Kind::NotFound => Error::new(
                Kind::ServerTooOld,
                format!(
                    "The server has no GET /api/v1/me route (HTTP 404). --to me needs Mothtrap server {ME_SERVER_VERSION} or later."
                ),
                format!("Give the user id with --to <USER_ID>, or update the server to {ME_SERVER_VERSION} or later."),
            ),
            _ => error,
        })?
        .json();
    body["data"]["user"]["id"].as_u64().ok_or_else(|| {
        Error::new(
            Kind::Unexpected,
            "The answer of GET /api/v1/me has no user id.",
            "Give the user id with --to <USER_ID>. Then report this problem to the administrator.",
        )
    })
}

fn describe(item: &Value) -> String {
    match &item["assignee"] {
        Value::Null => "has no assignee".to_owned(),
        assignee => format!(
            "assigned to {} (user {})",
            one_line(&output::cell(&assignee["name"])),
            output::cell(&assignee["id"])
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_assignee_is_a_user_id_me_or_none() {
        assert_eq!(parse_assignee("4"), Ok(Assignee::User(4)));
        assert_eq!(parse_assignee(" ME "), Ok(Assignee::Me));
        assert_eq!(parse_assignee("None"), Ok(Assignee::Nobody));
    }

    #[test]
    fn other_text_is_a_usage_error() {
        let email = parse_assignee("ana@example.com").expect_err("an email");
        assert_eq!(email.code(), "assign_by_email_not_supported");
        assert_eq!(email.exit_code(), 2);
        for text in ["", "0", "-4", "+4", "ana", "4a"] {
            let error = parse_assignee(text).expect_err("not an assignee");
            assert_eq!(error.code(), "invalid_assignee", "{text:?}");
        }
    }

    #[test]
    fn the_text_names_the_assignee() {
        assert_eq!(describe(&json!({"assignee": null})), "has no assignee");
        assert_eq!(
            describe(&json!({"assignee": {"id": 4, "name": "Ana"}})),
            "assigned to Ana (user 4)"
        );
    }
}
