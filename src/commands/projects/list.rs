//! `mothtrap projects list`: the projects that the token can see, one page
//! at a time or all of them with `--all`.

use clap::Args;
use serde_json::{Value, json};

use super::{ABILITY, LIST_COMMAND};
use crate::commands::{Context, Reply};
use crate::error::{Error, Kind};
use crate::output;
use crate::registry::Meta;

/// The registry entry of `mothtrap projects list`.
pub const META: Meta = Meta {
    path: &["projects", "list"],
    examples: &[
        "mothtrap projects list",
        "mothtrap projects list --all --fields id,slug,name",
        "mothtrap projects list --limit 5",
    ],
    endpoint: Some("GET /api/v1/projects"),
    ability: Some(ABILITY),
    data: concat!(
        "{items[{id, organization_id, name, slug, platform, event_retention_days, ",
        "rate_limit_per_minute, grouping_version, created_at}], next_cursor}"
    ),
    exit_codes: &[
        Kind::Unexpected,
        Kind::Usage,
        Kind::NoCredentials,
        Kind::TokenRejected,
        Kind::MissingAbility,
        Kind::Validation,
        Kind::Server,
        Kind::Network,
        Kind::RateLimited,
        Kind::LocalFile,
    ],
    writes: false,
    needs_person: false,
};

/// The arguments of `mothtrap projects list`.
#[derive(Debug, Clone, Args)]
#[expect(
    clippy::doc_markdown,
    reason = "The doc comments are the help text, and the terminal shows backticks as they are."
)]
pub struct ListArgs {
    /// Get all the pages. Then next_cursor is null.
    #[arg(long, conflicts_with = "cursor")]
    pub all: bool,

    /// The number of projects in each page of the server, from 1 to 100. The server default is 25.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u8).range(1..=100))]
    pub limit: Option<u8>,

    /// Start at this cursor: the next_cursor of an earlier page.
    #[arg(long, value_name = "CURSOR")]
    pub cursor: Option<String>,
}

/// The columns of the text table: the field and the header.
const COLUMNS: [(&str, &str); 5] = [
    ("id", "ID"),
    ("slug", "SLUG"),
    ("name", "NAME"),
    ("platform", "PLATFORM"),
    ("organization_id", "ORGANIZATION"),
];

/// Runs the command. The data is `{items, next_cursor}`.
pub async fn run(args: &ListArgs, context: &Context) -> Result<Reply, Error> {
    let client = context.client()?;
    let path = match args.limit {
        Some(limit) => format!("/projects?per_page={limit}"),
        None => "/projects".to_owned(),
    };
    let mut pages = client.pages(&path)?.starting_at(args.cursor.as_deref());
    let mut items = Vec::new();
    let mut next_cursor = None;
    while let Some(page) = pages.next().await? {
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

/// The text for a person: a table, then a hint when more pages exist. The
/// names of `--fields` replace the default columns.
fn text(data: &Value, fields: &[String]) -> String {
    let items = data["items"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut text = if items.is_empty() {
        "No projects.".to_owned()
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
            .map(|item| columns.iter().map(|(field, _)| output::cell(&item[field])).collect())
            .collect();
        output::table(&headers, &rows)
    };
    if let Some(cursor) = data["next_cursor"].as_str() {
        text.push_str("\n\nMore projects exist. Run ");
        text.push_str(LIST_COMMAND);
        text.push_str(" --cursor ");
        text.push_str(cursor);
        text.push_str(", or add --all.");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(next_cursor: Option<&str>) -> Value {
        json!({
            "items": [
                {"id": 1, "organization_id": 1, "name": "Shop", "slug": "shop", "platform": "laravel"},
                {"id": 12, "organization_id": 2, "name": "Blog app", "slug": "blog", "platform": null},
            ],
            "next_cursor": next_cursor,
        })
    }

    #[test]
    fn the_text_is_a_table() {
        insta::assert_snapshot!(text(&data(None), &[]));
    }

    #[test]
    fn the_text_names_the_cursor_of_the_next_page() {
        insta::assert_snapshot!(text(&data(Some("eyJpZCI6MTJ9")), &[]));
    }

    #[test]
    fn the_fields_are_the_columns() {
        let fields = vec!["slug".to_owned(), "id".to_owned()];

        insta::assert_snapshot!(text(&data(None), &fields));
    }

    #[test]
    fn an_empty_list_says_so() {
        assert_eq!(text(&json!({"items": [], "next_cursor": null}), &[]), "No projects.");
    }
}
