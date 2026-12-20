//! `mothtrap issues assign <ID>... --to <USER_ID|EMAIL|me|none>`: set or
//! remove the assignee of issues.
//!
//! - A user id sets that user. The user must be a member of the
//!   organization of the project, or the server answers 422.
//! - An email sets the member with that email. Server v0.8.0 (slice S5)
//!   takes `assignee_email`. The CLI first reads the server version. An
//!   older server stops the command with exit 33 before it changes an issue.
//!   A non-member email gets 422 on `assignee_email`.
//! - `none` removes the assignee.
//! - `me` is the user of the token. The CLI reads the id from
//!   `GET /api/v1/me`, which server v0.7.0 adds. An older server answers 404,
//!   and the CLI stops with exit 33 before it changes an issue.

use clap::Args;
use serde_json::{Value, json};

use super::change::{self, Change};
use super::{WRITE_ABILITY, one_line, parse_ids};
use crate::client::Client;
use crate::commands::me::{self, Feature, MIN_SERVER_VERSION};
use crate::commands::{Context, Reply};
use crate::error::{Error, Kind};
use crate::output;
use crate::registry::Meta;

/// The registry entry of `mothtrap issues assign`.
pub const META: Meta = Meta {
    path: &["issues", "assign"],
    examples: &[
        "mothtrap issues assign MOTH-123 --to 4",
        "mothtrap issues assign MOTH-123 MOTH-124 --to me",
        "mothtrap issues assign MOTH-123 --to ana@example.com",
        "mothtrap issues assign 41 --to none",
    ],
    endpoint: Some(
        "PATCH /api/v1/issues/{issue} with {assignee_id} or {assignee_email}, one request for each id. --to me first reads GET /api/v1/me (server v0.7.0). An email needs server v0.8.0.",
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

    /// The new assignee: a user id, the email of a member (server v0.8.0 or later), me (the user of the token, server v0.7.0 or later), or none to remove the assignee.
    #[arg(long, value_name = "USER_ID|EMAIL|me|none", required = true)]
    pub to: String,
}

/// The value of `--to`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Assignee {
    User(u64),
    Email(String),
    Me,
    Nobody,
}

/// The CLI flag of each body field, for the items of a `422`.
const FIELD_FLAGS: &[(&str, &str)] = &[("assignee_id", "--to"), ("assignee_email", "--to")];

/// Runs the command. The data is `{items}`.
pub async fn run(args: &AssignArgs, context: &Context) -> Result<Reply, Error> {
    let ids = parse_ids(&args.ids)?;
    let assignee = parse_assignee(&args.to)?;
    let client = context.client()?;
    let body = match assignee {
        Assignee::User(id) => json!({ "assignee_id": id }),
        Assignee::Email(email) => {
            if !me::server_supports(&client, Feature::AssignByEmail).await? {
                return Err(me::feature_too_old(
                    "--to <EMAIL>",
                    Feature::AssignByEmail,
                    client.server_version(),
                    &format!(
                        "Give the user id with --to <USER_ID>, or update the server to {} or later.",
                        Feature::AssignByEmail.min_version()
                    ),
                ));
            }
            json!({ "assignee_email": email })
        }
        Assignee::Me => json!({ "assignee_id": current_user_id(&client).await? }),
        Assignee::Nobody => json!({ "assignee_id": null }),
    };
    let change = Change {
        body,
        fields: &["assignee"],
        describe,
        field_flags: FIELD_FLAGS,
    };
    change::run(&client, ids, &change, context).await
}

fn parse_assignee(text: &str) -> Result<Assignee, Error> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("me") {
        return Ok(Assignee::Me);
    }
    if text.eq_ignore_ascii_case("none") {
        return Ok(Assignee::Nobody);
    }
    if is_email(text) {
        return Ok(Assignee::Email(text.to_owned()));
    }
    match text.parse::<u64>() {
        Ok(id) if id > 0 && text.bytes().all(|byte| byte.is_ascii_digit()) => Ok(Assignee::User(id)),
        _ => Err(Error::usage(
            "invalid_assignee",
            format!("{} is not a user id, an email, me or none.", one_line(text)),
            "Give --to <USER_ID>, --to <EMAIL>, --to me or --to none.",
        )),
    }
}

/// True for text in the form `local@domain` with no space. The server does
/// the full check: it accepts only the email of a member.
fn is_email(text: &str) -> bool {
    match text.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && !domain.is_empty()
                && !domain.contains('@')
                && !text
                    .chars()
                    .any(|character| character.is_whitespace() || character.is_control())
        }
        None => false,
    }
}

/// The id of the user of the token, from `GET /api/v1/me`.
async fn current_user_id(client: &Client) -> Result<u64, Error> {
    let me = me::fetch(
        client,
        "--to me",
        &format!("Give the user id with --to <USER_ID>, or update the server to {MIN_SERVER_VERSION} or later."),
    )
    .await?;
    me.user_id().ok_or_else(|| {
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
    fn the_assignee_is_a_user_id_an_email_me_or_none() {
        assert_eq!(parse_assignee("4"), Ok(Assignee::User(4)));
        assert_eq!(
            parse_assignee(" Ana@Example.com "),
            Ok(Assignee::Email("Ana@Example.com".to_owned()))
        );
        assert_eq!(parse_assignee(" ME "), Ok(Assignee::Me));
        assert_eq!(parse_assignee("None"), Ok(Assignee::Nobody));
    }

    #[test]
    fn other_text_is_a_usage_error() {
        for text in [
            "",
            "0",
            "-4",
            "+4",
            "ana",
            "4a",
            "@example.com",
            "ana@",
            "a@b@c",
            "ana @example.com",
        ] {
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
