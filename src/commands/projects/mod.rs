//! `mothtrap projects`: list the projects, or show one project.
//!
//! The user names a project by its id, its slug or `org-slug/project-slug`.
//! [`resolve`] gives the [`Project`] that the other project commands, for
//! example `issues list`, put in their paths.
//!
//! - A value of digits only is an id. The CLI sends it as it is.
//! - Server v0.8.0 and later (slice S6) take a slug or `org/slug` in the
//!   path. The CLI sends the value with the slash as `%2F`. A slug in two
//!   organizations of the user gets 409, and the CLI exits 2 with each choice.
//! - An older server takes only the id. The CLI finds the id in the pages of
//!   the project list. For `org/slug`, it gets the organization ids from
//!   `GET /api/v1/me`.

pub mod list;
pub mod show;

use serde_json::Value;

use crate::client::{Client, path_segment};
use crate::commands::me::{self, Feature};
use crate::config::Settings;
use crate::error::{Error, Kind};
use crate::output::{self, ErrorItem};

/// The ability of each route of this group.
pub const ABILITY: &str = "projects:read";

/// The command that lists the projects. `next` names it when a project is not found.
pub const LIST_COMMAND: &str = "mothtrap projects list";

/// The page size of the slug lookup: the largest page of the server.
const LOOKUP_PAGE_SIZE: u8 = 100;

/// The text of the server 409 before the choices.
const CHOICES_MARKER: &str = "Use one of: ";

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

/// A project as the CLI puts it in the API paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// The path segment: the id, or the URL-encoded slug or `org%2Fslug`.
    segment: String,
    /// The id or the value that the user gave, for the messages and for
    /// the `next` commands.
    label: String,
    /// True when the path has a slug. Then a 409 can be a slug in two
    /// organizations.
    by_slug: bool,
}

impl Project {
    fn by_id(id: u64) -> Self {
        Self {
            segment: id.to_string(),
            label: id.to_string(),
            by_slug: false,
        }
    }

    fn by_slug(wanted: &str) -> Self {
        Self {
            segment: path_segment(wanted),
            label: wanted.to_owned(),
            by_slug: true,
        }
    }

    /// The API path of the project with `rest` after it, for example
    /// `/projects/acme%2Fweb/issues` for `/issues`.
    pub fn path(&self, rest: &str) -> String {
        format!("/projects/{}{rest}", self.segment)
    }

    /// The id or the value that the user gave.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The error of a project that the server does not find (exit 21).
    pub fn not_found(&self) -> Error {
        if self.by_slug {
            Error::new(
                Kind::NotFound,
                format!(
                    "No project that the token can see has the slug {} (HTTP 404).",
                    self.label
                ),
                "Check the slug. The project list shows the id and the slug of each project that the token can see.",
            )
            .with_code("project_not_found")
            .with_next(LIST_COMMAND)
        } else {
            not_found_text(&self.label)
        }
    }

    /// The error of a request with the project in the path. A 404 is a
    /// missing project (exit 21). A 409 for a slug in two organizations
    /// exits 2 with each choice. Each other error stays as it is.
    pub fn map_error(&self, error: Error) -> Error {
        match error.kind() {
            Kind::NotFound => self.not_found(),
            Kind::Conflict if self.by_slug => ambiguous_on_server(&self.label, error.message()).unwrap_or(error),
            _ => error,
        }
    }
}

/// The forms of a project value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Name<'a> {
    Id(u64),
    Slug(&'a str),
    OrgSlug(&'a str, &'a str),
}

/// The form of `wanted`. A value of digits only is an id. A value with one
/// slash is `org-slug/project-slug`. Another slash is a usage error.
fn parse_name(wanted: &str) -> Result<Name<'_>, Error> {
    if let Some(id) = parse_id(wanted) {
        return Ok(Name::Id(id));
    }
    match wanted.split_once('/') {
        None => Ok(Name::Slug(wanted)),
        Some((organization, slug)) if !organization.is_empty() && !slug.is_empty() && !slug.contains('/') => {
            Ok(Name::OrgSlug(organization, slug))
        }
        Some(_) => Err(Error::usage(
            "invalid_project",
            format!(
                "{} is not a project id, a slug or org-slug/project-slug.",
                printable(wanted)
            ),
            "Give the id, the slug, or the organization slug and the project slug with one slash, for example acme/shop.",
        )),
    }
}

/// The project of an id, a slug or `org/slug`. An id needs no request. For
/// a slug, the CLI first reads the server version (see [`me::server_supports`]).
pub async fn resolve(client: &Client, wanted: &str) -> Result<Project, Error> {
    let name = parse_name(wanted)?;
    if let Name::Id(id) = name {
        return Ok(Project::by_id(id));
    }
    if me::server_supports(client, Feature::ProjectSlugs).await? {
        return Ok(Project::by_slug(wanted));
    }
    let id = match name {
        Name::OrgSlug(organization, slug) => {
            let organizations = organization_ids(client, organization).await?;
            if organizations.is_empty() {
                return Err(slug_not_found(wanted));
            }
            find_by_slug(client, slug, Some(&organizations), wanted).await?
        }
        Name::Slug(slug) => find_by_slug(client, slug, None, wanted).await?,
        Name::Id(id) => id,
    };
    Ok(Project::by_id(id))
}

/// The id of a value with digits only.
fn parse_id(value: &str) -> Option<u64> {
    if value.bytes().all(|byte| byte.is_ascii_digit()) {
        value.parse().ok().filter(|id| *id > 0)
    } else {
        None
    }
}

/// The ids of the organizations of the user with the slug `organization`,
/// from `GET /api/v1/me`. The comparison ignores case.
async fn organization_ids(client: &Client, organization: &str) -> Result<Vec<u64>, Error> {
    let me = me::fetch(
        client,
        "A project name with an organization slug",
        "Give the project id or the project slug.",
    )
    .await?;
    Ok(me.data["organizations"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|item| {
            item["slug"]
                .as_str()
                .is_some_and(|slug| slug.eq_ignore_ascii_case(organization))
        })
        .filter_map(|item| item["id"].as_u64())
        .collect())
}

/// Finds the id of the project with `slug` in each page of the list. The
/// comparison ignores case. `organizations` keeps only the projects of
/// these organizations. A slug is unique in one organization only, so two
/// matches exit 2 with each choice. `wanted` is the value of the user.
async fn find_by_slug(client: &Client, slug: &str, organizations: Option<&[u64]>, wanted: &str) -> Result<u64, Error> {
    let mut pages = client.pages(&format!("/projects?per_page={LOOKUP_PAGE_SIZE}"))?;
    let mut matches = Vec::new();
    while let Some(page) = pages.next().await? {
        matches.extend(page.items.into_iter().filter(|item| {
            let slug_matches = item["slug"]
                .as_str()
                .is_some_and(|candidate| candidate.eq_ignore_ascii_case(slug));
            let organization_matches =
                organizations.is_none_or(|ids| item["organization_id"].as_u64().is_some_and(|id| ids.contains(&id)));
            slug_matches && organization_matches
        }));
    }

    match matches.as_slice() {
        [] => Err(slug_not_found(wanted)),
        [one] => one["id"].as_u64().ok_or_else(|| {
            Error::new(
                Kind::Unexpected,
                format!("The project with the slug {wanted} has no numeric id in the list."),
                "Check that --url is a Mothtrap instance. Then report this problem to the administrator.",
            )
        }),
        many => Err(ambiguous(wanted, many)),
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
    not_found_text(&id.to_string())
}

fn not_found_text(id: &str) -> Error {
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

/// The error of a 409 for a slug in two organizations of the user, with
/// the choices of the server text, for example "... Use one of: acme/web,
/// beta/web.". `None` when the text has no choices.
fn ambiguous_on_server(slug: &str, message: &str) -> Option<Error> {
    let (_, list) = message.split_once(CHOICES_MARKER)?;
    let list = list.trim().trim_end_matches('.');
    let choices: Vec<ErrorItem> = list
        .split(',')
        .map(str::trim)
        .filter(|choice| !choice.is_empty() && !choice.contains(char::is_whitespace))
        .map(|choice| {
            let message = match choice.split_once('/') {
                Some((organization, project)) => format!("Project {project} in organization {organization}."),
                None => format!("Project {choice}."),
            };
            ErrorItem {
                code: "project_choice".to_owned(),
                message: printable(&message),
                fix: "Use this value to show this project.".to_owned(),
                next: Some(format!("mothtrap projects show {}", printable(choice))),
            }
        })
        .collect();
    if choices.is_empty() {
        return None;
    }
    Some(
        Error::usage(
            "ambiguous_project",
            format!(
                "The slug {slug} matches {} projects in different organizations (HTTP 409).",
                choices.len()
            ),
            "Run the command again with organization-slug/project-slug. The next items of errors list each project.",
        )
        .with_choices(choices),
    )
}

/// The text of a value on one line.
fn printable(text: &str) -> String {
    text.chars()
        .map(|character| if character.is_control() { ' ' } else { character })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Setting, Source};

    #[test]
    fn a_project_name_is_an_id_a_slug_or_an_org_slug() {
        assert_eq!(parse_name("42"), Ok(Name::Id(42)));
        assert_eq!(parse_name("shop"), Ok(Name::Slug("shop")));
        assert_eq!(parse_name("acme/shop"), Ok(Name::OrgSlug("acme", "shop")));
        assert_eq!(parse_name("acme/2024"), Ok(Name::OrgSlug("acme", "2024")));
        for text in ["acme/", "/shop", "a/b/c", "/"] {
            assert_eq!(
                parse_name(text).expect_err("not a name").code(),
                "invalid_project",
                "{text:?}"
            );
        }
    }

    #[test]
    fn the_slug_path_encodes_the_slash() {
        assert_eq!(
            Project::by_slug("acme/web").path("/issues"),
            "/projects/acme%2Fweb/issues"
        );
        assert_eq!(Project::by_slug("web").path(""), "/projects/web");
        assert_eq!(Project::by_id(3).path("/releases"), "/projects/3/releases");
    }

    #[test]
    fn a_409_with_choices_gives_one_item_for_each_choice() {
        let conflict = Error::from_status(
            409,
            "/projects/web",
            br#"{"message":"The project slug `web` is in more than one of your organizations. Use one of: acme/web, beta/web."}"#,
        );

        let error = Project::by_slug("web").map_error(conflict);

        assert_eq!(error.exit_code(), 2);
        assert_eq!(error.code(), "ambiguous_project");
        let items = error.items();
        assert_eq!(items.len(), 3);
        assert_eq!(items[1].message, "Project web in organization acme.");
        assert_eq!(items[1].next.as_deref(), Some("mothtrap projects show acme/web"));
        assert_eq!(items[2].next.as_deref(), Some("mothtrap projects show beta/web"));
    }

    #[test]
    fn another_409_stays_a_conflict() {
        let conflict = Error::from_status(409, "/projects/web", br#"{"message":"Busy."}"#);
        assert_eq!(Project::by_slug("web").map_error(conflict.clone()).exit_code(), 3);
        assert_eq!(Project::by_id(3).map_error(conflict).exit_code(), 3);
    }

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
