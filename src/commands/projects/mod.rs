//! `mothtrap projects`: list the projects, or show one project.
//!
//! Server v0.6.0 takes only a numeric id in `/projects/{project}`. Thus the
//! CLI finds the id of a slug in the project list. Server slice S6 adds slugs
//! in the paths. Then the CLI can drop the lookup for a server that supports
//! it. The other project commands, for example `issues list`, use
//! [`resolve_id`] too.

pub mod list;
pub mod show;

use serde_json::Value;

use crate::client::Client;
use crate::config::Settings;
use crate::error::{Error, Kind};
use crate::output::{self, ErrorItem};

/// The ability of each route of this group.
pub const ABILITY: &str = "projects:read";

/// The command that lists the projects. `next` names it when a project is not found.
pub const LIST_COMMAND: &str = "mothtrap projects list";

/// The page size of the slug lookup: the largest page of the server.
const LOOKUP_PAGE_SIZE: u8 = 100;

/// The project that the user named: the argument, or else the project of the
/// settings (`--project`, then `MOTHTRAP_PROJECT`, then `.mothtrap.json`).
/// Without one, the error has exit code 22.
pub fn wanted(argument: Option<&str>, settings: &Settings) -> Result<String, Error> {
    let value = match argument {
        Some(value) => value,
        None => settings
            .project
            .as_ref()
            .map(|project| project.value.as_str())
            .ok_or_else(no_project)?,
    };
    let value = value.trim();
    if value.is_empty() {
        return Err(no_project());
    }
    Ok(value.to_owned())
}

/// The id of a project id or slug. A value of digits only is an id. For a
/// slug, the CLI reads each page of the project list.
pub async fn resolve_id(client: &Client, wanted: &str) -> Result<u64, Error> {
    match parse_id(wanted) {
        Some(id) => Ok(id),
        None => find_by_slug(client, wanted).await,
    }
}

/// The id of a value with digits only.
fn parse_id(value: &str) -> Option<u64> {
    if value.bytes().all(|byte| byte.is_ascii_digit()) {
        value.parse().ok().filter(|id| *id > 0)
    } else {
        None
    }
}

/// Finds the id of the project with `slug` in each page of the list. The
/// comparison ignores case. A slug is unique in one organization only, so
/// two matches exit 2 with each choice.
async fn find_by_slug(client: &Client, slug: &str) -> Result<u64, Error> {
    let mut pages = client.pages(&format!("/projects?per_page={LOOKUP_PAGE_SIZE}"))?;
    let mut matches = Vec::new();
    while let Some(page) = pages.next().await? {
        matches.extend(page.items.into_iter().filter(|item| {
            item["slug"]
                .as_str()
                .is_some_and(|candidate| candidate.eq_ignore_ascii_case(slug))
        }));
    }

    match matches.as_slice() {
        [] => Err(slug_not_found(slug)),
        [one] => one["id"].as_u64().ok_or_else(|| {
            Error::new(
                Kind::Unexpected,
                format!("The project with the slug {slug} has no numeric id in the list."),
                "Check that --url is a Mothtrap instance. Then report this problem to the administrator.",
            )
        }),
        many => Err(ambiguous(slug, many)),
    }
}

fn no_project() -> Error {
    Error::new(
        Kind::MissingContext,
        "No project given.",
        "Give the id or the slug of a project with --project, set MOTHTRAP_PROJECT, or add \"project\" to .mothtrap.json.",
    )
    .with_code("no_project")
    .with_next(LIST_COMMAND)
}

fn slug_not_found(slug: &str) -> Error {
    Error::new(
        Kind::NotFound,
        format!("No project that the token can see has the slug {slug}."),
        "Check the slug. The project list shows the id and the slug of each project that the token can see.",
    )
    .with_code("project_not_found")
    .with_next(LIST_COMMAND)
}

/// The error of a project id that the server does not find (exit 21).
pub fn id_not_found(id: u64) -> Error {
    Error::new(
        Kind::NotFound,
        format!("No project that the token can see has the id {id} (HTTP 404)."),
        "Check the id. A project of another organization also gives 404.",
    )
    .with_code("project_not_found")
    .with_next(LIST_COMMAND)
}

/// The error of a slug in two or more organizations. Each choice is one more
/// item of `errors`, with the command that shows that project.
fn ambiguous(slug: &str, matches: &[Value]) -> Error {
    let choices = matches
        .iter()
        .map(|project| {
            let id = output::cell(&project["id"]);
            ErrorItem {
                code: "project_choice".to_owned(),
                message: format!(
                    "Project {id}: {} in organization {}.",
                    output::cell(&project["name"]),
                    output::cell(&project["organization_id"])
                ),
                fix: "Use this id to show this project.".to_owned(),
                next: Some(format!("mothtrap projects show {id}")),
            }
        })
        .collect();
    Error::usage(
        "ambiguous_project",
        format!(
            "The slug {slug} matches {} projects in different organizations.",
            matches.len()
        ),
        "Run the command again with the id of one project. The next items of errors list each project.",
    )
    .with_choices(choices)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Setting, Source};

    #[test]
    fn digits_only_is_an_id() {
        assert_eq!(parse_id("42"), Some(42));
        assert_eq!(parse_id("0"), None);
        assert_eq!(parse_id("shop"), None);
        assert_eq!(parse_id("4a"), None);
        assert_eq!(parse_id("-4"), None);
    }

    #[test]
    fn the_argument_wins_over_the_settings() {
        let settings = Settings {
            project: Some(Setting {
                value: "shop".to_owned(),
                source: Source::Env("MOTHTRAP_PROJECT"),
            }),
            ..Settings::default()
        };

        assert_eq!(wanted(Some(" 12 "), &settings).expect("a project"), "12");
        assert_eq!(wanted(None, &settings).expect("a project"), "shop");
        assert_eq!(
            wanted(None, &Settings::default()).expect_err("no project").exit_code(),
            22
        );
        assert_eq!(wanted(Some(" "), &settings).expect_err("empty").exit_code(), 22);
    }
}
