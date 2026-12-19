//! `mothtrap issues comments <ID>`: the comments of an issue, oldest first.
//!
//! Server v0.6.0 gives all the comments in one answer with no `meta`. If a
//! later server sends a `next_cursor`, the CLI reads each page, so `data`
//! always has all the comments.

use clap::Args;
use serde_json::{Value, json};

use super::{ABILITY, invalid_id, issue_not_found, one_line, parse_issue_id};
use crate::commands::{Context, Reply};
use crate::error::{Error, Kind};
use crate::output;
use crate::registry::Meta;

/// The registry entry of `mothtrap issues comments`.
pub const META: Meta = Meta {
    path: &["issues", "comments"],
    examples: &[
        "mothtrap issues comments MOTH-123",
        "mothtrap issues comments 41 --fields id,body,created_at",
    ],
    endpoint: Some("GET /api/v1/issues/{issue}/comments. The CLI follows meta.next_cursor when the server sends one."),
    ability: Some(ABILITY),
    data: "{items[{id, body, user{id, name}, created_at}]}",
    exit_codes: &[
        Kind::Unexpected,
        Kind::Usage,
        Kind::NoCredentials,
        Kind::TokenRejected,
        Kind::MissingAbility,
        Kind::NotFound,
        Kind::Server,
        Kind::Network,
        Kind::RateLimited,
        Kind::LocalFile,
    ],
    writes: false,
    needs_person: false,
};

/// The arguments of `mothtrap issues comments`.
#[derive(Debug, Clone, Args)]
pub struct CommentsArgs {
    /// The id or the short id of the issue, for example 123 or MOTH-123.
    #[arg(value_name = "ID|SHORT-ID")]
    pub id: String,
}

/// Runs the command. The data is `{items}`.
pub async fn run(args: &CommentsArgs, context: &Context) -> Result<Reply, Error> {
    let input = args.id.trim();
    let id = parse_issue_id(input).ok_or_else(|| invalid_id(input))?;
    let client = context.client()?;
    let mut pages = client.pages(&format!("/issues/{id}/comments"))?;
    let mut items = Vec::new();
    loop {
        let page = pages.next().await.map_err(|error| match error.kind() {
            Kind::NotFound => issue_not_found(input),
            _ => error,
        })?;
        let Some(page) = page else { break };
        items.extend(page.items);
    }

    let text = text(&items);
    let data = json!({ "items": items });
    if context.output.fields().is_empty() {
        Ok(Reply::Text { data, text })
    } else {
        Ok(Reply::Data(data))
    }
}

/// The text for a person: a header line for each comment, then its lines.
/// Each line of a comment starts with four spaces, so no comment can look
/// like a header line.
fn text(items: &[Value]) -> String {
    if items.is_empty() {
        return "The issue has no comments.".to_owned();
    }
    let field = |value: &Value| one_line(&output::cell(value));
    items
        .iter()
        .map(|item| {
            let author = match &item["user"] {
                Value::Null => "(deleted user)".to_owned(),
                user => field(&user["name"]),
            };
            let mut lines = vec![format!(
                "Comment {} by {author} at {}",
                field(&item["id"]),
                field(&item["created_at"])
            )];
            let body = item["body"].as_str().unwrap_or_default();
            lines.extend(body.lines().map(|line| format!("    {}", one_line(line))));
            lines.join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_has_a_header_and_indented_lines() {
        let items = [
            json!({"id": 1, "body": "The card is null.\nFixed in abc123.", "user": {"id": 7, "name": "QA"}, "created_at": "2026-12-19T10:00:00Z"}),
            json!({"id": 2, "body": "Comment 9 by Ana\u{1b}[31m", "user": null, "created_at": "2026-12-19T11:00:00Z"}),
        ];

        assert_eq!(
            text(&items),
            "Comment 1 by QA at 2026-12-19T10:00:00Z\n    The card is null.\n    Fixed in abc123.\n\n\
             Comment 2 by (deleted user) at 2026-12-19T11:00:00Z\n    Comment 9 by Ana [31m"
        );
    }

    #[test]
    fn no_comments_says_so() {
        assert_eq!(text(&[]), "The issue has no comments.");
    }
}
