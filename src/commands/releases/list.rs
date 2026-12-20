//! `mothtrap releases list`: the releases of the project, newest first, one
//! page at a time or all of them with `--all`.
//!
//! Server v0.6.0 has no filter on this route, only the pages.

use clap::Args;
use serde_json::{Value, json};

use super::ABILITY;
use crate::commands::{Context, PageArgs, Reply, list_table, next_page_hint, projects};
use crate::error::{Error, Kind};
use crate::registry::Meta;

/// The registry entry of `mothtrap releases list`.
pub const META: Meta = Meta {
    path: &["releases", "list"],
    examples: &[
        "mothtrap releases list",
        "mothtrap releases list --project shop --limit 5 --fields version,events,new_issues",
        "mothtrap releases list --all",
    ],
    endpoint: Some(
        "GET /api/v1/projects/{project}/releases. A server older than v0.8.0 gets the project id: the CLI finds a slug in GET /api/v1/projects.",
    ),
    ability: Some(ABILITY),
    data: concat!(
        "{items[{id, version, created_at, first_event, last_event, events, new_issues, ",
        "last_deploy{environment, deployed_at}}], next_cursor}"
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
        Kind::ServerTooOld,
        Kind::LocalFile,
    ],
    writes: false,
    needs_person: false,
};

/// The arguments of `mothtrap releases list`. The project comes from the
/// global `--project` flag, `MOTHTRAP_PROJECT` or `.mothtrap.json`.
#[derive(Debug, Clone, Args)]
pub struct ListArgs {
    #[command(flatten)]
    pub pages: PageArgs,
}

/// The columns of the text table: the field and the header.
const COLUMNS: [(&str, &str); 6] = [
    ("id", "ID"),
    ("version", "VERSION"),
    ("events", "EVENTS"),
    ("new_issues", "NEW ISSUES"),
    ("last_event", "LAST EVENT"),
    ("created_at", "CREATED"),
];

/// Runs the command. The data is `{items, next_cursor}`.
pub async fn run(args: &ListArgs, context: &Context) -> Result<Reply, Error> {
    let settings = context.settings()?;
    let client = context.client_with(&settings)?;
    let wanted = projects::wanted(None, &settings)?;
    let project = projects::resolve(&client, &wanted).await?;
    let (items, next_cursor) = args
        .pages
        .read(&client, &project.path("/releases"), |error| project.map_error(error))
        .await?;

    let data = json!({ "items": items, "next_cursor": next_cursor });
    let text = text(&data, context.output.fields());
    Ok(Reply::Text { data, text })
}

/// The text for a person: a table, then a hint when more pages exist.
fn text(data: &Value, fields: &[String]) -> String {
    let items = data["items"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut text = if items.is_empty() {
        "The project has no releases.".to_owned()
    } else {
        list_table(items, &COLUMNS, fields)
    };
    next_page_hint(&mut text, "releases", data["next_cursor"].as_str());
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_is_a_table_with_one_line_for_each_release() {
        let data = json!({
            "items": [
                {"id": 8, "version": "shop@2.4.1", "events": 17, "new_issues": 2, "last_event": "2026-12-19T08:30:00Z", "created_at": "2026-12-18T09:00:00Z"},
                {"id": 7, "version": "shop@2.4.0", "events": 0, "new_issues": 0, "last_event": null, "created_at": "2026-12-17T09:00:00Z"},
            ],
            "next_cursor": "c2",
        });

        insta::assert_snapshot!(text(&data, &[]));
    }

    #[test]
    fn an_empty_list_says_so() {
        assert_eq!(
            text(&json!({"items": [], "next_cursor": null}), &[]),
            "The project has no releases."
        );
    }
}
