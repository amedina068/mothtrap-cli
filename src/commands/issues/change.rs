//! The batch of a state change: one `PATCH /api/v1/issues/{issue}` for each
//! id, one id at a time, in the order of the arguments.
//!
//! `resolve`, `unresolve`, `mute` and `assign` use it. The server has no
//! bulk route for API tokens, so the CLI sends one request for each id.
//!
//! - Each id gets one item in `data.items`, in the order of the arguments.
//! - An item that worked has `ok: true` and the fields of the command.
//! - An item that failed has `ok: false` and the `code` of its error in
//!   `error`. The full error is in `errors`.
//! - An error that only one issue has (404, 409, 422, or a role that is too
//!   low in the project of that issue) does not stop the other ids.
//! - Another error, for example a rejected token, stops the batch, because
//!   the next ids get the same error. Each id after it has `error:
//!   "not_sent"`.
//! - The exit code is the code of the first error.
//!
//! The server answers 200 with the state of the issue also when nothing
//! changes, for example a resolve of a resolved issue. The answer does not
//! say that nothing changed, so the CLI cannot mark the item "unchanged".
//! Such an item has `ok: true`, and the exit code is 0.

use reqwest::Method;
use serde_json::{Map, Value, json};

use super::{IssueRef, issue_not_found, one_line, use_short_ids};
use crate::client::Client;
use crate::commands::{Context, Reply};
use crate::error::{Error, Kind};

/// The `error` value of an id that the CLI did not send because an earlier
/// error stopped the batch.
pub const NOT_SENT: &str = "not_sent";

/// The exit codes of `resolve`, `unresolve` and `mute`, in the order of
/// the table.
pub const EXIT_CODES: &[Kind] = &[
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
    Kind::LocalFile,
];

/// One state change for each id of a batch.
#[derive(Debug, Clone)]
pub struct Change {
    /// The JSON body of each `PATCH`.
    pub body: Value,
    /// The fields of the server answer that each item keeps, after `id`,
    /// `short_id` and `ok`.
    pub fields: &'static [&'static str],
    /// The text of an item that worked, after the short id.
    pub describe: fn(&Value) -> String,
    /// The CLI flag of each body field, for the items of a `422`.
    pub field_flags: &'static [(&'static str, &'static str)],
}

/// Sends the change for each id and gives the reply.
pub async fn run(client: &Client, mut ids: Vec<IssueRef>, change: &Change, context: &Context) -> Result<Reply, Error> {
    use_short_ids(client, &mut ids).await?;
    let mut items = Vec::with_capacity(ids.len());
    let mut errors = Vec::new();
    let mut stopped = false;
    for issue in &ids {
        if stopped {
            items.push(failed(issue.id, NOT_SENT));
            continue;
        }
        match send(client, issue, change).await {
            Ok(answer) => items.push(success(issue.id, &answer, change.fields)),
            Err(error) => {
                items.push(failed(issue.id, error.code()));
                stopped = !only_this_issue(error.kind());
                errors.push(error);
            }
        }
    }

    let text = items
        .iter()
        .map(|item| text_line(item, change.describe))
        .collect::<Vec<_>>()
        .join("\n");
    let data = json!({ "items": items });
    if !errors.is_empty() {
        return Ok(Reply::Partial { data, text, errors });
    }
    if context.output.fields().is_empty() {
        Ok(Reply::Text { data, text })
    } else {
        Ok(Reply::Data(data))
    }
}

/// True for an error of one issue. The batch then goes on with the next id.
fn only_this_issue(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::NotFound | Kind::Validation | Kind::Conflict | Kind::RoleTooLow
    )
}

/// Sends one `PATCH` and gives the issue fields of the answer.
async fn send(client: &Client, issue: &IssueRef, change: &Change) -> Result<Map<String, Value>, Error> {
    let path = issue.path("");
    let body = client
        .send(Method::PATCH, &path, Some(&change.body))
        .await
        .map_err(|error| match error.kind() {
            Kind::NotFound => issue_not_found(&issue.input),
            Kind::Validation => error.with_field_flags(change.field_flags).with_subject(&issue.input),
            _ => error.with_subject(&issue.input),
        })?
        .json();
    match body.get("data") {
        Some(Value::Object(answer)) => Ok(answer.clone()),
        _ => Err(Error::new(
            Kind::Unexpected,
            format!("{}: the answer of PATCH {path} has no issue in \"data\".", issue.input),
            "Check that --url is a Mothtrap instance. Then report this problem to the administrator.",
        )),
    }
}

/// The item of an id that worked: `id`, `short_id`, `ok` and the fields.
fn success(id: u64, issue: &Map<String, Value>, fields: &[&str]) -> Value {
    let mut item = Map::new();
    item.insert("id".to_owned(), issue.get("id").cloned().unwrap_or_else(|| json!(id)));
    item.insert(
        "short_id".to_owned(),
        issue.get("short_id").cloned().unwrap_or(Value::Null),
    );
    item.insert("ok".to_owned(), Value::Bool(true));
    for field in fields {
        item.insert((*field).to_owned(), issue.get(*field).cloned().unwrap_or(Value::Null));
    }
    Value::Object(item)
}

fn failed(id: u64, code: &str) -> Value {
    json!({ "id": id, "ok": false, "error": code })
}

/// One line of the text output for one item.
fn text_line(item: &Value, describe: fn(&Value) -> String) -> String {
    if item["ok"] == true {
        let name = match item["short_id"].as_str() {
            Some(short_id) => one_line(short_id),
            None => item["id"].to_string(),
        };
        return format!("{name}  {}", describe(item));
    }
    match item["error"].as_str() {
        Some(NOT_SENT) => format!("{}  not sent: an earlier error stopped the batch", item["id"]),
        Some(code) => format!("{}  failed: {code}", item["id"]),
        None => format!("{}  failed", item["id"]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(item: &Value) -> String {
        format!("now {}", item["status"].as_str().unwrap_or("-"))
    }

    #[test]
    fn an_item_keeps_the_named_fields_in_order() {
        let issue = json!({"id": 12, "short_id": "MOTH-12", "status": "muted", "title": "x", "muted_until": null});
        let issue = issue.as_object().expect("an object");

        let item = success(12, issue, &["status", "muted_until"]);

        assert_eq!(
            item,
            json!({"id": 12, "short_id": "MOTH-12", "ok": true, "status": "muted", "muted_until": null})
        );
        let keys: Vec<&str> = item.as_object().expect("an item").keys().map(String::as_str).collect();
        assert_eq!(keys, ["id", "short_id", "ok", "status", "muted_until"]);
    }

    #[test]
    fn the_text_has_one_line_for_each_item() {
        let lines = [
            json!({"id": 12, "short_id": "MOTH-12", "ok": true, "status": "resolved"}),
            failed(98, "issue_not_found"),
            failed(14, NOT_SENT),
        ]
        .iter()
        .map(|item| text_line(item, status))
        .collect::<Vec<_>>();

        assert_eq!(
            lines,
            [
                "MOTH-12  now resolved",
                "98  failed: issue_not_found",
                "14  not sent: an earlier error stopped the batch"
            ]
        );
    }

    #[test]
    fn only_an_error_of_one_issue_lets_the_batch_go_on() {
        for kind in [Kind::NotFound, Kind::Validation, Kind::Conflict, Kind::RoleTooLow] {
            assert!(only_this_issue(kind), "{kind:?}");
        }
        for kind in [
            Kind::TokenRejected,
            Kind::MissingAbility,
            Kind::Server,
            Kind::Network,
            Kind::RateLimited,
            Kind::Unexpected,
        ] {
            assert!(!only_this_issue(kind), "{kind:?}");
        }
    }
}
