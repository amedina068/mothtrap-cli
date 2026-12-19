//! `mothtrap projects show [ID|SLUG]`: one project with its connection values.
//!
//! A value of digits only is an id. Another value is a slug. Server v0.6.0
//! takes no slug in the path, so the CLI reads each page of the project list
//! to find the id of the slug. Then it gets the project by id.

use clap::Args;
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::{ABILITY, LIST_COMMAND};
use crate::client::Client;
use crate::commands::{Context, Reply};
use crate::error::{Error, Kind};
use crate::output::{self, ErrorItem};
use crate::registry::Meta;

/// The registry entry of `mothtrap projects show`.
pub const META: Meta = Meta {
    path: &["projects", "show"],
    examples: &[
        "mothtrap projects show 12",
        "mothtrap projects show shop",
        "mothtrap projects show --fields id,slug,connection",
    ],
    endpoint: Some("GET /api/v1/projects/{project}. A slug first reads GET /api/v1/projects to find the id."),
    ability: Some(ABILITY),
    data: concat!(
        "{project{id, organization_id, name, slug, platform, event_retention_days, ",
        "rate_limit_per_minute, grouping_version, created_at}, ",
        "connection{id, name, slug, dsn, rollbar{endpoint, item_url, access_token, access_token_masked}, ",
        "mothtrap{url, server_key, server_key_hint, browser_key, browser_key_allowed_origins}, rustybar}}"
    ),
    exit_codes: &[
        Kind::Unexpected,
        Kind::Usage,
        Kind::NoCredentials,
        Kind::TokenRejected,
        Kind::MissingAbility,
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

/// The arguments of `mothtrap projects show`.
#[derive(Debug, Clone, Args)]
#[expect(
    clippy::doc_markdown,
    reason = "The doc comments are the help text, and the terminal shows backticks as they are."
)]
pub struct ShowArgs {
    /// The id or the slug of the project. Digits only is an id. Without it, the CLI uses MOTHTRAP_PROJECT, then .mothtrap.json.
    #[arg(value_name = "ID|SLUG")]
    pub project: Option<String>,

    /// Show a full server token of the connection. Without this flag, the CLI masks it.
    #[arg(long)]
    pub show_secret: bool,
}

/// The characters at the start of a masked key that stay visible, as on the server.
const VISIBLE_CHARACTERS: usize = 4;

/// The page size of the slug lookup: the largest page of the server.
const LOOKUP_PAGE_SIZE: u8 = 100;

/// Runs the command. The data is `{project, connection}`.
pub async fn run(args: &ShowArgs, context: &Context) -> Result<Reply, Error> {
    let settings = context.settings()?;
    let client = context.client_with(&settings)?;
    let wanted = match &args.project {
        Some(value) => value.trim().to_owned(),
        None => settings
            .project
            .as_ref()
            .map(|project| project.value.clone())
            .ok_or_else(no_project)?,
    };
    if wanted.is_empty() {
        return Err(no_project());
    }

    let id = match parse_id(&wanted) {
        Some(id) => id,
        None => find_by_slug(&client, &wanted).await?,
    };
    let body = client
        .send(Method::GET, &format!("/projects/{id}"), None)
        .await
        .map_err(|error| match error.kind() {
            Kind::NotFound => id_not_found(id),
            _ => error,
        })?
        .json();

    let mut project = match body.get("data") {
        Some(Value::Object(object)) => object.clone(),
        _ => {
            return Err(Error::new(
                Kind::Unexpected,
                format!("The answer of /projects/{id} has no project in \"data\"."),
                "Check that --url is a Mothtrap instance. Then report this problem to the administrator.",
            ));
        }
    };
    let mut connection = project.remove("connection").unwrap_or(Value::Null);
    if !args.show_secret {
        mask_secrets(&mut connection);
    }

    let data = json!({ "project": project, "connection": connection });
    if context.output.fields().is_empty() {
        let text = text(&data);
        Ok(Reply::Text { data, text })
    } else {
        Ok(Reply::Data(data))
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
        "Pass the id or the slug of a project, set MOTHTRAP_PROJECT, or add \"project\" to .mothtrap.json.",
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

fn id_not_found(id: u64) -> Error {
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

/// Masks each full server token of the connection. The server sends the full
/// Rollbar `post_server_item` token to an owner or an admin with a
/// `projects:write` token. The CLI shows it only with `--show-secret`.
fn mask_secrets(connection: &mut Value) {
    if let Some(rollbar) = connection.get_mut("rollbar").and_then(Value::as_object_mut)
        && rollbar.get("access_token_masked") != Some(&Value::Bool(true))
        && mask_string(rollbar, "access_token")
    {
        rollbar.insert("access_token_masked".to_owned(), Value::Bool(true));
    }
    for name in ["mothtrap", "rustybar"] {
        if let Some(keys) = connection.get_mut(name).and_then(Value::as_object_mut) {
            mask_string(keys, "server_key");
        }
    }
}

/// Masks the string at `key`. Returns true when a string was there.
fn mask_string(object: &mut Map<String, Value>, key: &str) -> bool {
    match object.get_mut(key) {
        Some(Value::String(text)) => {
            *text = mask(text);
            true
        }
        _ => false,
    }
}

/// The first characters of a secret, then a dot for each other character.
fn mask(secret: &str) -> String {
    secret
        .chars()
        .enumerate()
        .map(|(index, character)| if index < VISIBLE_CHARACTERS { character } else { '•' })
        .collect()
}

/// The text for a person.
fn text(data: &Value) -> String {
    let project = &data["project"];
    let connection = &data["connection"];
    let mothtrap = &connection["mothtrap"];
    let rate_limit = match &project["rate_limit_per_minute"] {
        Value::Null => "the instance default".to_owned(),
        value => format!("{} events a minute", output::cell(value)),
    };
    let origins = match mothtrap["browser_key_allowed_origins"].as_array() {
        Some(origins) if !origins.is_empty() => origins.iter().map(output::cell).collect::<Vec<_>>().join(", "),
        _ => "-".to_owned(),
    };
    let server_key = match &mothtrap["server_key"] {
        Value::String(key) => key.clone(),
        _ => output::cell(&mothtrap["server_key_hint"]),
    };

    let rows = [
        ("Name", output::cell(&project["name"])),
        ("Organization", output::cell(&project["organization_id"])),
        ("Platform", output::cell(&project["platform"])),
        (
            "Retention",
            format!("{} days", output::cell(&project["event_retention_days"])),
        ),
        ("Rate limit", rate_limit),
        ("Created", output::cell(&project["created_at"])),
    ];
    let connection_rows = [
        ("URL", output::cell(&mothtrap["url"])),
        ("Server key", server_key),
        ("Browser key", output::cell(&mothtrap["browser_key"])),
        ("Allowed origins", origins),
        ("Sentry DSN", output::cell(&connection["dsn"])),
        ("Rollbar token", output::cell(&connection["rollbar"]["access_token"])),
    ];

    let mut lines = vec![format!(
        "Project {} (id {})",
        output::cell(&project["slug"]),
        output::cell(&project["id"])
    )];
    lines.extend(
        rows.iter()
            .map(|(label, value)| format!("  {:17}{value}", format!("{label}:"))),
    );
    lines.push(String::new());
    lines.push("Connection".to_owned());
    lines.extend(
        connection_rows
            .iter()
            .map(|(label, value)| format!("  {:17}{value}", format!("{label}:"))),
    );
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> Value {
        json!({
            "project": {
                "id": 3,
                "organization_id": 2,
                "name": "Shop",
                "slug": "shop",
                "platform": "laravel",
                "event_retention_days": 90,
                "rate_limit_per_minute": null,
                "grouping_version": 2,
                "created_at": "2026-12-01T10:00:00Z",
            },
            "connection": {
                "id": 3,
                "name": "Shop",
                "slug": "shop",
                "dsn": null,
                "rollbar": {"access_token": "abcd••••", "access_token_masked": true},
                "mothtrap": {
                    "url": "https://errors.example.com",
                    "server_key": null,
                    "server_key_hint": "mts_••••abcd",
                    "browser_key": "mtp_browser",
                    "browser_key_allowed_origins": ["https://shop.example.com", "https://www.shop.example.com"],
                },
            },
        })
    }

    #[test]
    fn the_text_shows_the_project_and_the_connection() {
        insta::assert_snapshot!(text(&data()));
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
    fn a_full_server_token_is_masked() {
        let mut connection = json!({
            "rollbar": {"access_token": "0123456789", "access_token_masked": false},
            "mothtrap": {"server_key": "mts_not-a-real-key"},
            "rustybar": {"server_key": null},
        });

        mask_secrets(&mut connection);

        assert_eq!(
            connection,
            json!({
                "rollbar": {"access_token": "0123••••••", "access_token_masked": true},
                "mothtrap": {"server_key": "mts_••••••••••••••"},
                "rustybar": {"server_key": null},
            })
        );
    }

    #[test]
    fn a_masked_token_stays_as_the_server_sent_it() {
        let mut connection = json!({"rollbar": {"access_token": "abcd••••", "access_token_masked": true}});
        let before = connection.clone();

        mask_secrets(&mut connection);

        assert_eq!(connection, before);
    }
}
