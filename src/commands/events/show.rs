//! `mothtrap events show <EVENT_ID>`: one event of the project with its
//! issue, the stack trace and the code locations.
//!
//! The answer has the shape of `issues show`, so the CLI uses the same item:
//! `code_locations` from the in-app frames, and the event data under
//! `untrusted_event_data` with a `notice`.

use clap::Args;
use reqwest::Method;
use serde_json::Value;

use super::ABILITY;
use crate::commands::issues::{one_line, show};
use crate::commands::{Context, Reply, projects};
use crate::error::{Error, Kind};
use crate::registry::Meta;

/// The registry entry of `mothtrap events show`.
pub const META: Meta = Meta {
    path: &["events", "show"],
    examples: &[
        "mothtrap events show 0f3c2a4e-8d1b-4c3a-9e5f-1a2b3c4d5e6f",
        "mothtrap events show 0f3c2a4e8d1b4c3a9e5f1a2b3c4d5e6f --project shop --fields id,title,code_locations",
    ],
    endpoint: Some(
        "GET /api/v1/projects/{project}/events/{event}. The CLI builds code_locations from the in-app frames.",
    ),
    ability: Some(ABILITY),
    data: concat!(
        "{issue{id, short_id, project_id, title, culprit, level, platform, status, is_regression, ",
        "regressed_at, resolved_at, resolved_in_release, resolved_in_next_release, muted_until, first_seen, ",
        "first_release, last_release, assignee{id, name}, last_seen, times_seen, users_seen}, ",
        "code_locations[{filename, abs_path, lineno, colno, function, module, pre_context[], context_line, ",
        "post_context[], source_url}], notice, ",
        "untrusted_event_data{event, navigation, exceptions[{type, value, module, mechanism, frames[], raw_frames}], ",
        "breadcrumbs[], tags[], user, request, contexts, laravel, tickets[], suspect_commits}}"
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

/// The arguments of `mothtrap events show`. The project comes from the
/// global `--project` flag, `MOTHTRAP_PROJECT` or `.mothtrap.json`.
#[derive(Debug, Clone, Args)]
pub struct ShowArgs {
    /// The event id that the SDK sent: a UUID, with or without hyphens.
    #[arg(value_name = "EVENT_ID")]
    pub event: String,
}

/// Runs the command. The data is `{issue, code_locations, notice,
/// untrusted_event_data}`.
pub async fn run(args: &ShowArgs, context: &Context) -> Result<Reply, Error> {
    let event = args.event.trim();
    if !is_event_id(event) {
        return Err(Error::usage(
            "invalid_event_id",
            format!("{} is not an event id.", one_line(event)),
            "Give the UUID of the event, for example 0f3c2a4e-8d1b-4c3a-9e5f-1a2b3c4d5e6f. events list shows the ids.",
        ));
    }
    let settings = context.settings()?;
    let client = context.client_with(&settings)?;
    let wanted = projects::wanted(None, &settings)?;
    let project = projects::resolve(&client, &wanted).await?;

    let path = project.path(&format!("/events/{event}"));
    let body = client
        .send(Method::GET, &path, None)
        .await
        .map_err(|error| match error.kind() {
            Kind::NotFound => not_found(event, project.label()),
            _ => project.map_error(error),
        })?
        .json();
    let Some(Value::Object(detail)) = body.get("data") else {
        return Err(Error::new(
            Kind::Unexpected,
            format!("The answer of {path} has no event in \"data\"."),
            "Check that --url is a Mothtrap instance. Then report this problem to the administrator.",
        ));
    };

    let data = show::item(detail.clone());
    if context.output.fields().is_empty() {
        let text = show::text(&data);
        Ok(Reply::Text { data, text })
    } else {
        Ok(Reply::Data(data))
    }
}

/// True for a UUID with or without hyphens: 32 hex digits. The server reads
/// the same forms.
fn is_event_id(text: &str) -> bool {
    let hex: Vec<char> = text.chars().filter(|character| *character != '-').collect();
    hex.len() == 32 && hex.iter().all(char::is_ascii_hexdigit) && text.len() <= 36
}

fn not_found(event: &str, project: &str) -> Error {
    Error::new(
        Kind::NotFound,
        format!("Project {project} has no event {event} that the token can see (HTTP 404)."),
        "Check the event id and the project. The retention period can also remove an old event.",
    )
    .with_code("event_not_found")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_id_is_a_uuid_with_or_without_hyphens() {
        assert!(is_event_id("0f3c2a4e-8d1b-4c3a-9e5f-1a2b3c4d5e6f"));
        assert!(is_event_id("0F3C2A4E8D1B4C3A9E5F1A2B3C4D5E6F"));
        for text in [
            "",
            "0f3c2a4e",
            "not-an-event",
            "0f3c2a4e-8d1b-4c3a-9e5f-1a2b3c4d5e6g",
            "0f3c2a4e-8d1b-4c3a-9e5f-1a2b3c4d5e6f0",
            "0f3c-2a4e-8d1b-4c3a-9e5f-1a2b-3c4d-5e6f-",
        ] {
            assert!(!is_event_id(text), "{text:?}");
        }
    }
}
