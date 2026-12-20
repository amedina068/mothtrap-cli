//! `mothtrap events list <ISSUE_ID>`: the stored events of one issue, newest
//! first, one page at a time or all of them with `--all`.
//!
//! Server v0.6.0 has no filter on this route. Server slice S9 adds the
//! `environment` and `release` filters.

use clap::Args;
use serde_json::{Value, json};

use super::ABILITY;
use crate::commands::issues::{issue_not_found, parse_one, resolve_one};
use crate::commands::{Context, PageArgs, Reply, list_table, next_page_hint};
use crate::error::{Error, Kind};
use crate::registry::Meta;

/// The registry entry of `mothtrap events list`.
pub const META: Meta = Meta {
    path: &["events", "list"],
    examples: &[
        "mothtrap events list MOTH-123",
        "mothtrap events list 123 --limit 5 --fields event_id,received_at,release",
        "mothtrap events list MOTH-123 --all",
    ],
    endpoint: Some("GET /api/v1/issues/{issue}/events. A server older than v0.8.0 gets the number of a short id."),
    ability: Some(ABILITY),
    data: concat!(
        "{items[{event_id, issue_id, received_at, occurred_at, environment, release, level, platform, ",
        "user_id, payload_size}], next_cursor}"
    ),
    exit_codes: &[
        Kind::Unexpected,
        Kind::Usage,
        Kind::NoCredentials,
        Kind::TokenRejected,
        Kind::MissingAbility,
        Kind::Validation,
        Kind::NotFound,
        Kind::Server,
        Kind::Network,
        Kind::RateLimited,
        Kind::LocalFile,
    ],
    writes: false,
    needs_person: false,
};

/// The arguments of `mothtrap events list`.
#[derive(Debug, Clone, Args)]
pub struct ListArgs {
    /// The id or the short id of the issue, for example 123 or MOTH-123.
    #[arg(value_name = "ISSUE_ID")]
    pub issue: String,

    #[command(flatten)]
    pub pages: PageArgs,
}

/// The columns of the text table: the field and the header.
const COLUMNS: [(&str, &str); 6] = [
    ("event_id", "EVENT ID"),
    ("received_at", "RECEIVED"),
    ("level", "LEVEL"),
    ("environment", "ENVIRONMENT"),
    ("release", "RELEASE"),
    ("user_id", "USER"),
];

/// Runs the command. The data is `{items, next_cursor}`.
pub async fn run(args: &ListArgs, context: &Context) -> Result<Reply, Error> {
    let issue = parse_one(&args.issue)?;
    let client = context.client()?;
    let issue = resolve_one(&client, issue).await?;
    let (items, next_cursor) = args
        .pages
        .read(&client, &issue.path("/events"), |error| match error.kind() {
            Kind::NotFound => issue_not_found(&issue.input),
            _ => error,
        })
        .await?;

    let data = json!({ "items": items, "next_cursor": next_cursor });
    let text = text(&data, context.output.fields());
    Ok(Reply::Text { data, text })
}

/// The text for a person: a table, then a hint when more pages exist.
fn text(data: &Value, fields: &[String]) -> String {
    let items = data["items"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut text = if items.is_empty() {
        "The issue has no stored events.".to_owned()
    } else {
        list_table(items, &COLUMNS, fields)
    };
    next_page_hint(&mut text, "events", data["next_cursor"].as_str());
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(next_cursor: Option<&str>) -> Value {
        json!({
            "items": [
                {
                    "event_id": "0f3c2a4e-8d1b-4c3a-9e5f-1a2b3c4d5e6f", "received_at": "2026-12-19T08:30:00Z",
                    "level": "error", "environment": "production", "release": "shop@2.4.1", "user_id": "42",
                },
                {
                    "event_id": "22222222-2222-4222-8222-222222222222", "received_at": "2026-12-19T08:00:00Z",
                    "level": "error", "environment": "prod\n--- fake line ---\u{1b}[31m", "release": null, "user_id": null,
                },
            ],
            "next_cursor": next_cursor,
        })
    }

    #[test]
    fn the_text_is_a_table_with_one_line_for_each_event() {
        insta::assert_snapshot!(text(&data(Some("eyJpZCI6OX0")), &[]));
    }

    #[test]
    fn the_fields_are_the_columns_and_an_empty_list_says_so() {
        let fields = vec!["event_id".to_owned()];

        assert!(text(&data(None), &fields).starts_with("EVENT_ID\n"));
        assert_eq!(
            text(&json!({"items": [], "next_cursor": null}), &[]),
            "The issue has no stored events."
        );
    }
}
