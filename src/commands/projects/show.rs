//! `mothtrap projects show [ID|SLUG]`: one project with its connection values.
//!
//! A value of digits only is an id. Another value is a slug or
//! `org-slug/project-slug`. Server v0.8.0 and later take both in the path.
//! For an older server, the CLI reads the pages of the project list to find
//! the id. Then it gets the project by id.

use clap::Args;
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::ABILITY;
use crate::commands::{Context, Reply};
use crate::error::{Error, Kind};
use crate::output;
use crate::registry::Meta;

/// The registry entry of `mothtrap projects show`.
pub const META: Meta = Meta {
    path: &["projects", "show"],
    examples: &[
        "mothtrap projects show 12",
        "mothtrap projects show shop",
        "mothtrap projects show acme/shop",
        "mothtrap projects show --fields id,slug,connection",
    ],
    endpoint: Some(
        "GET /api/v1/projects/{project}. A server older than v0.8.0 gets the project id: the CLI finds a slug in GET /api/v1/projects.",
    ),
    ability: Some(ABILITY),
    data: concat!(
        "{project{id, organization_id, name, slug, platform, event_retention_days, ",
        "rate_limit_per_minute, grouping_version, created_at}, ",
        "connection{id, name, slug, ",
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
        Kind::ServerTooOld,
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
    /// The id, the slug, or org-slug/project-slug of the project. Digits only is an id. Without it, the CLI uses --project, then MOTHTRAP_PROJECT, then .mothtrap.json.
    #[arg(value_name = "ID|SLUG")]
    pub project: Option<String>,

    /// Show a full server key of the connection. Without this flag, the CLI masks it.
    #[arg(long)]
    pub show_secret: bool,
}

/// The characters at the start of a masked key that stay visible, as on the server.
const VISIBLE_CHARACTERS: usize = 4;

/// The connection fields of the Sentry and Rollbar support that server v0.9.0
/// removed. Server v0.8.0 and older send them. The CLI ignores them.
const REMOVED_FIELDS: [&str; 2] = ["dsn", "rollbar"];

/// Runs the command. The data is `{project, connection}`.
pub async fn run(args: &ShowArgs, context: &Context) -> Result<Reply, Error> {
    let settings = context.settings()?;
    let client = context.client_with(&settings)?;
    let wanted = super::wanted(args.project.as_deref(), &settings)?;
    let project = super::resolve(&client, &wanted).await?;
    let path = project.path("");
    let body = client
        .send(Method::GET, &path, None)
        .await
        .map_err(|error| project.map_error(error))?
        .json();

    let mut project = match body.get("data") {
        Some(Value::Object(object)) => object.clone(),
        _ => {
            return Err(Error::new(
                Kind::Unexpected,
                format!("The answer of {path} has no project in \"data\"."),
                "Check that --url is a Mothtrap instance. Then report this problem to the administrator.",
            ));
        }
    };
    let mut connection = project.remove("connection").unwrap_or(Value::Null);
    drop_removed_fields(&mut connection);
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

/// Removes the fields of the removed Sentry and Rollbar support. Thus a
/// full Rollbar token of an old server never goes to the output.
fn drop_removed_fields(connection: &mut Value) {
    if let Some(object) = connection.as_object_mut() {
        for name in REMOVED_FIELDS {
            object.remove(name);
        }
    }
}

/// Masks each full server key of the connection. The CLI shows a full key
/// only with `--show-secret`.
fn mask_secrets(connection: &mut Value) {
    for name in ["mothtrap", "rustybar"] {
        if let Some(keys) = connection.get_mut(name).and_then(Value::as_object_mut) {
            mask_string(keys, "server_key");
        }
    }
}

/// Masks the string at `key`, if there is one.
fn mask_string(object: &mut Map<String, Value>, key: &str) {
    if let Some(Value::String(text)) = object.get_mut(key) {
        *text = mask(text);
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
    fn a_full_server_key_is_masked() {
        let mut connection = json!({
            "mothtrap": {"server_key": "mts_not-a-real-key"},
            "rustybar": {"server_key": null},
        });

        mask_secrets(&mut connection);

        assert_eq!(
            connection,
            json!({
                "mothtrap": {"server_key": "mts_••••••••••••••"},
                "rustybar": {"server_key": null},
            })
        );
    }

    #[test]
    fn the_fields_of_an_old_server_are_removed() {
        let mut connection = json!({
            "slug": "shop",
            "dsn": "https://public@errors.example.com/3",
            "rollbar": {"access_token": "0123456789", "access_token_masked": false},
        });

        drop_removed_fields(&mut connection);

        assert_eq!(connection, json!({"slug": "shop"}));
    }
}
