//! `mothtrap releases`: list the releases of a project.
//!
//! Server v0.6.0 takes only the numeric release id in the paths, and the
//! release list has no version filter. Thus [`find_by_version`] reads each
//! page of the list to find a release. Server slice S8 adds `?version=`.

pub mod list;

use serde_json::{Value, json};

use crate::client::Client;
use crate::commands::projects;
use crate::error::{Error, Kind};

/// The ability of each read route of this group.
pub const ABILITY: &str = "releases:read";

/// The ability of the upload route.
pub const WRITE_ABILITY: &str = "releases:write";

/// The page size of the version lookup: the largest page of the server.
const LOOKUP_PAGE_SIZE: u8 = 100;

/// The release of the project with exactly this version, as `{id, version}`.
/// The CLI reads the pages of the release list, newest first, until it finds
/// the version.
pub async fn find_by_version(client: &Client, project_id: u64, version: &str) -> Result<Value, Error> {
    let path = format!("/projects/{project_id}/releases?per_page={LOOKUP_PAGE_SIZE}");
    let mut pages = client.pages(&path)?;
    loop {
        let page = pages.next().await.map_err(|error| match error.kind() {
            Kind::NotFound => projects::id_not_found(project_id),
            _ => error,
        })?;
        let Some(page) = page else { break };
        if let Some(release) = page.items.iter().find(|item| item["version"] == version) {
            return Ok(json!({ "id": release["id"], "version": release["version"] }));
        }
    }
    Err(Error::new(
        Kind::NotFound,
        format!("Project {project_id} has no release with the version {version}."),
        "Check the version. It must be the exact release text that the SDK and the upload send.",
    )
    .with_code("release_not_found")
    .with_next(format!("mothtrap releases list --project {project_id}")))
}
