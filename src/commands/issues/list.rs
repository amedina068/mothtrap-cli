//! `mothtrap issues list`: the issues of the project, with the filters of the
//! dashboard, one page at a time or all of them with `--all`.
//!
//! Each filter flag maps to one query parameter of
//! `GET /api/v1/projects/{project}/issues`. The server checks the values.

use clap::Args;
use serde_json::{Value, json};

use super::{ABILITY, one_line};
use crate::client::with_query;
use crate::commands::{Context, Reply, projects};
use crate::error::{Error, Kind};
use crate::output;
use crate::registry::Meta;

/// The registry entry of `mothtrap issues list`.
pub const META: Meta = Meta {
    path: &["issues", "list"],
    examples: &[
        "mothtrap issues list",
        "mothtrap issues list --project shop --level error --sort events --limit 10",
        "mothtrap issues list --status all --query MOTH-123 --fields id,short_id,title",
        "mothtrap issues list --all --env production --release shop@2.4.0 --tag browser:Chrome",
    ],
    endpoint: Some(
        "GET /api/v1/projects/{project}/issues. A project slug first reads GET /api/v1/projects to find the id.",
    ),
    ability: Some(ABILITY),
    data: concat!(
        "{items[{id, short_id, project_id, title, culprit, level, platform, status, is_regression, ",
        "regressed_at, resolved_at, resolved_in_release, resolved_in_next_release, muted_until, ",
        "first_seen, first_release, last_release, assignee{id, name}, last_seen, times_seen, users_seen}], ",
        "next_cursor}"
    ),
    exit_codes: &[
        Kind::Unexpected,
        Kind::Usage,
        Kind::NoCredentials,
        Kind::TokenRejected,
        Kind::MissingAbility,
        Kind::Validation,
        Kind::NotFound,
        Kind::MissingContext,
        Kind::Server,
        Kind::Network,
        Kind::RateLimited,
        Kind::LocalFile,
    ],
    writes: false,
    needs_person: false,
};

/// The values of `--status`, as the server takes them.
const STATUSES: [&str; 4] = ["unresolved", "resolved", "muted", "all"];

/// The values of `--level`, from the most severe to the least.
const LEVELS: [&str; 6] = ["fatal", "critical", "error", "warning", "info", "debug"];

/// The values of `--sort`. Each sort is descending.
const SORTS: [&str; 4] = ["last_seen", "first_seen", "events", "users"];

/// The arguments of `mothtrap issues list`. The project comes from the global
/// `--project` flag, `MOTHTRAP_PROJECT` or `.mothtrap.json`.
#[derive(Debug, Clone, Args)]
#[expect(
    clippy::doc_markdown,
    reason = "The doc comments are the help text, and the terminal shows backticks as they are."
)]
pub struct ListArgs {
    /// Keep the issues with this status. The server default is unresolved.
    #[arg(long, value_name = "STATUS", value_parser = STATUSES)]
    pub status: Option<String>,

    /// Keep the issues of this level. Repeat the flag to keep more levels.
    #[arg(long, value_name = "LEVEL", value_parser = LEVELS)]
    pub level: Vec<String>,

    /// Keep the issues with an event in this environment.
    #[arg(long = "env", visible_alias = "environment", value_name = "ENV")]
    pub environment: Option<String>,

    /// Keep the issues with an event in this release version.
    #[arg(long, value_name = "VERSION")]
    pub release: Option<String>,

    /// Keep the issues with an event that has this tag. Repeat the flag to need more tags. The server takes at most 3.
    #[arg(long, value_name = "KEY:VALUE", value_parser = parse_tag)]
    pub tag: Vec<String>,

    /// Keep the issues with this text in the title or the culprit. A short id, for example MOTH-123, also matches.
    #[arg(long, value_name = "TEXT")]
    pub query: Option<String>,

    /// The order of the issues, always descending. The server default is last_seen.
    #[arg(long, value_name = "SORT", value_parser = SORTS)]
    pub sort: Option<String>,

    /// Get all the pages. Then next_cursor is null.
    #[arg(long, conflicts_with = "cursor")]
    pub all: bool,

    /// The number of issues in each page of the server, from 1 to 100. The server default is 25.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u8).range(1..=100))]
    pub limit: Option<u8>,

    /// Start at this cursor: the next_cursor of an earlier page.
    #[arg(long, value_name = "CURSOR")]
    pub cursor: Option<String>,
}

/// The columns of the text table: the field and the header.
const COLUMNS: [(&str, &str); 7] = [
    ("short_id", "ID"),
    ("status", "STATUS"),
    ("level", "LEVEL"),
    ("times_seen", "EVENTS"),
    ("users_seen", "USERS"),
    ("last_seen", "LAST SEEN"),
    ("title", "TITLE"),
];

/// Runs the command. The data is `{items, next_cursor}`.
pub async fn run(args: &ListArgs, context: &Context) -> Result<Reply, Error> {
    let settings = context.settings()?;
    let client = context.client_with(&settings)?;
    let wanted = projects::wanted(None, &settings)?;
    let project_id = projects::resolve_id(&client, &wanted).await?;

    let params = query_params(args);
    let pairs: Vec<(&str, &str)> = params.iter().map(|(key, value)| (*key, value.as_str())).collect();
    let path = with_query(&format!("/projects/{project_id}/issues"), &pairs);
    let mut pages = client.pages(&path)?.starting_at(args.cursor.as_deref());
    let mut items = Vec::new();
    let mut next_cursor = None;
    loop {
        let page = pages.next().await.map_err(|error| match error.kind() {
            Kind::NotFound => projects::id_not_found(project_id),
            _ => error,
        })?;
        let Some(page) = page else { break };
        items.extend(page.items);
        next_cursor = page.next_cursor;
        if !args.all {
            break;
        }
    }

    let data = json!({ "items": items, "next_cursor": next_cursor });
    let text = text(&data, context.output.fields());
    Ok(Reply::Text { data, text })
}

/// The query parameters of the server for the flags, in a fixed order. One
/// level or tag is text. Two or more are a list: `level[]=a&level[]=b`.
fn query_params(args: &ListArgs) -> Vec<(&'static str, String)> {
    let mut params = Vec::new();
    if let Some(status) = &args.status {
        params.push(("status", status.clone()));
    }
    push_list(&mut params, "level", "level[]", &args.level);
    if let Some(environment) = &args.environment {
        params.push(("environment", environment.clone()));
    }
    if let Some(release) = &args.release {
        params.push(("release", release.clone()));
    }
    push_list(&mut params, "tag", "tag[]", &args.tag);
    if let Some(query) = &args.query {
        params.push(("query", query.clone()));
    }
    if let Some(sort) = &args.sort {
        params.push(("sort", sort.clone()));
    }
    if let Some(limit) = args.limit {
        params.push(("per_page", limit.to_string()));
    }
    params
}

fn push_list(params: &mut Vec<(&'static str, String)>, one: &'static str, many: &'static str, values: &[String]) {
    let key = if values.len() > 1 { many } else { one };
    params.extend(values.iter().map(|value| (key, value.clone())));
}

/// Checks a `--tag` value: a key, a colon and a value. The key ends at the
/// first colon, as on the server.
fn parse_tag(text: &str) -> Result<String, String> {
    match text.split_once(':') {
        Some((key, value)) if !key.trim().is_empty() && !value.trim().is_empty() => {
            Ok(format!("{}:{}", key.trim(), value.trim()))
        }
        _ => Err("a tag must be key:value, for example browser:Chrome".to_owned()),
    }
}

/// The text for a person: a table, then a hint when more pages exist. The
/// names of `--fields` replace the default columns.
fn text(data: &Value, fields: &[String]) -> String {
    let items = data["items"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut text = if items.is_empty() {
        "No issues match the filters.".to_owned()
    } else {
        let columns: Vec<(String, String)> = if fields.is_empty() {
            COLUMNS
                .iter()
                .map(|(field, header)| ((*field).to_owned(), (*header).to_owned()))
                .collect()
        } else {
            fields
                .iter()
                .map(|field| (field.clone(), field.to_uppercase()))
                .collect()
        };
        let headers: Vec<String> = columns.iter().map(|(_, header)| header.clone()).collect();
        let rows: Vec<Vec<String>> = items
            .iter()
            .map(|item| {
                columns
                    .iter()
                    .map(|(field, _)| one_line(&output::cell(&item[field])))
                    .collect()
            })
            .collect();
        output::table(&headers, &rows)
    };
    if let Some(cursor) = data["next_cursor"].as_str() {
        text.push_str("\n\nMore issues exist. Add --cursor ");
        text.push_str(cursor);
        text.push_str(" to the same command, or add --all.");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(next_cursor: Option<&str>) -> Value {
        json!({
            "items": [
                {
                    "id": 12, "short_id": "MOTH-12", "title": "RuntimeException: Card declined",
                    "status": "unresolved", "level": "error", "times_seen": 7, "users_seen": 2,
                    "last_seen": "2026-12-19T08:30:00Z",
                },
                {
                    "id": 9, "short_id": "MOTH-9", "title": "TypeError: x is undefined\nat line 2\u{1b}[31m",
                    "status": "muted", "level": "warning", "times_seen": 1204, "users_seen": 0,
                    "last_seen": "2026-12-18T22:01:00Z",
                },
            ],
            "next_cursor": next_cursor,
        })
    }

    #[test]
    fn the_text_is_a_table_with_one_line_for_each_issue() {
        insta::assert_snapshot!(text(&data(None), &[]));
    }

    #[test]
    fn the_text_names_the_cursor_of_the_next_page() {
        insta::assert_snapshot!(text(&data(Some("eyJpZCI6OX0")), &[]));
    }

    #[test]
    fn the_fields_are_the_columns() {
        let fields = vec!["id".to_owned(), "title".to_owned()];

        insta::assert_snapshot!(text(&data(None), &fields));
    }

    #[test]
    fn an_empty_list_says_so() {
        assert_eq!(
            text(&json!({"items": [], "next_cursor": null}), &[]),
            "No issues match the filters."
        );
    }

    #[test]
    fn a_tag_is_a_key_a_colon_and_a_value() {
        assert_eq!(parse_tag("browser:Chrome"), Ok("browser:Chrome".to_owned()));
        assert_eq!(
            parse_tag(" url : https://x.example/a:b "),
            Ok("url:https://x.example/a:b".to_owned())
        );
        for text in ["browser", ":Chrome", "browser:", " : "] {
            assert!(parse_tag(text).is_err(), "{text:?}");
        }
    }
}
