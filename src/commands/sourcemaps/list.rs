//! `mothtrap sourcemaps list --release <VERSION>`: the stored maps of one
//! release, by name.
//!
//! The route takes the release id, so the CLI first finds the id of the
//! version in the release list.

use clap::Args;
use serde_json::{Value, json};

use crate::commands::issues::one_line;
use crate::commands::releases::{self, ABILITY};
use crate::commands::{Context, PageArgs, Reply, list_table, next_page_hint, projects};
use crate::error::{Error, Kind};
use crate::output;
use crate::registry::Meta;

/// The registry entry of `mothtrap sourcemaps list`.
pub const META: Meta = Meta {
    path: &["sourcemaps", "list"],
    examples: &[
        "mothtrap sourcemaps list --release shop@2.4.1",
        "mothtrap sourcemaps list --release \"$(git rev-parse HEAD)\" --project 3 --all --fields name,size,debug_id",
    ],
    endpoint: Some(
        "GET /api/v1/projects/{project}/releases/{release}/source-maps. The CLI first reads GET /api/v1/projects/{project}/releases to find the id of the version.",
    ),
    ability: Some(ABILITY),
    data: concat!(
        "{release{id, version}, items[{id, name, source_file, debug_id, sha256, size, last_used_at, ",
        "created_at, updated_at}], next_cursor}"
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

/// The arguments of `mothtrap sourcemaps list`. The project comes from the
/// global `--project` flag, `MOTHTRAP_PROJECT` or `.mothtrap.json`.
#[derive(Debug, Clone, Args)]
pub struct ListArgs {
    /// The release version, exactly as the upload sent it.
    #[arg(long, value_name = "VERSION")]
    pub release: String,

    #[command(flatten)]
    pub pages: PageArgs,
}

/// The columns of the text table: the field and the header.
const COLUMNS: [(&str, &str); 5] = [
    ("id", "ID"),
    ("name", "NAME"),
    ("size", "SIZE"),
    ("debug_id", "DEBUG ID"),
    ("updated_at", "UPLOADED"),
];

/// Runs the command. The data is `{release, items, next_cursor}`.
pub async fn run(args: &ListArgs, context: &Context) -> Result<Reply, Error> {
    let settings = context.settings()?;
    let client = context.client_with(&settings)?;
    let wanted = projects::wanted(None, &settings)?;
    let project = projects::resolve(&client, &wanted).await?;
    let release = releases::find_by_version(&client, &project, &args.release).await?;
    let release_id = release["id"].as_u64().ok_or_else(|| {
        Error::new(
            Kind::Unexpected,
            format!("The release {} has no numeric id in the list.", args.release),
            "Check that --url is a Mothtrap instance. Then report this problem to the administrator.",
        )
    })?;
    let (items, next_cursor) = args
        .pages
        .read(
            &client,
            &project.path(&format!("/releases/{release_id}/source-maps")),
            |error| project.map_error(error),
        )
        .await?;

    let data = json!({ "release": release, "items": items, "next_cursor": next_cursor });
    let text = text(&data, context.output.fields());
    Ok(Reply::Text { data, text })
}

/// The text for a person: a table, then a hint when more pages exist.
fn text(data: &Value, fields: &[String]) -> String {
    let items = data["items"].as_array().map(Vec::as_slice).unwrap_or_default();
    let version = one_line(&output::cell(&data["release"]["version"]));
    let mut text = if items.is_empty() {
        format!("The release {version} has no source maps.")
    } else {
        format!(
            "Source maps of the release {version}:\n{}",
            list_table(items, &COLUMNS, fields)
        )
    };
    next_page_hint(&mut text, "source maps", data["next_cursor"].as_str());
    text
}
