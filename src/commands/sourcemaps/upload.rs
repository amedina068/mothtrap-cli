//! `mothtrap sourcemaps upload <DIR|FILE>... --release <VERSION>`: check the
//! source maps on this computer, then upload them in groups.
//!
//! - The CLI checks each map before the first request. A map that the server
//!   refuses stops the command, and the CLI sends nothing.
//! - Each request has at most 20 maps and 48 MiB. The CLI reads each map as
//!   a stream from the disk.
//! - A `422` or a `413` of one group does not stop the next groups. Another
//!   error stops them, because they get the same error.
//! - `--delete-after` removes the maps of a group only after the `201` of
//!   that group.

use std::path::PathBuf;

use clap::Args;
use reqwest::multipart::{Form, Part};
use serde_json::{Map, Value, json};

use super::local::{self, DEFAULT_URL_PREFIX, Group, Limits, MapFile, SERVER_REQUEST_MIB, human_size};
use crate::client::Client;
use crate::commands::projects::{self, Project};
use crate::commands::releases::WRITE_ABILITY;
use crate::commands::{Context, Reply};
use crate::error::{Error, Kind};
use crate::output::Messages;
use crate::registry::Meta;

/// The registry entry of `mothtrap sourcemaps upload`.
pub const META: Meta = Meta {
    path: &["sourcemaps", "upload"],
    examples: &[
        "mothtrap sourcemaps upload public/build/assets --release \"$(git rev-parse HEAD)\" --url-prefix '~/build/assets/'",
        "mothtrap sourcemaps upload dist --release shop@2.4.1 --dry-run",
        "mothtrap sourcemaps upload dist/app.js dist/vendor.js --release shop@2.4.1 --project 3 --delete-after",
    ],
    endpoint: Some(
        "POST /api/v1/projects/{project}/source-maps (multipart: release, url_prefix, files[]). One request for each group of at most 20 maps and 48 MiB.",
    ),
    ability: Some(WRITE_ABILITY),
    data: concat!(
        "{release{id, version}, dry_run, ",
        "files[{path, js_file, name, source_file, size, group, status, deleted, map}], ",
        "groups[{group, url_prefix, files, bytes, status, error}]}"
    ),
    exit_codes: &[
        Kind::Unexpected,
        Kind::Usage,
        Kind::NoCredentials,
        Kind::TokenRejected,
        Kind::MissingAbility,
        Kind::RoleTooLow,
        Kind::Validation,
        Kind::NotFound,
        Kind::MissingContext,
        Kind::Server,
        Kind::Network,
        Kind::RateLimited,
        Kind::ServerTooOld,
        Kind::LocalFile,
    ],
    writes: true,
    needs_person: false,
};

/// The arguments of `mothtrap sourcemaps upload`. The project comes from the
/// global `--project` flag, `MOTHTRAP_PROJECT` or `.mothtrap.json`.
#[derive(Debug, Clone, Args)]
pub struct UploadArgs {
    /// A folder of the build, a .map file, or a JS file. A folder gives each .map file under it.
    #[arg(value_name = "DIR|FILE", required = true, num_args = 1..)]
    pub paths: Vec<PathBuf>,

    /// The release of the build. It must be the release that the SDK sends, for example the commit SHA.
    #[arg(long, value_name = "VERSION")]
    pub release: String,

    /// The start of each map name: ~/ and the URL path of the folder, or a full URL for one host only.
    #[arg(long, value_name = "PREFIX", default_value = DEFAULT_URL_PREFIX)]
    pub url_prefix: String,

    /// Check the maps and print the groups, the files and the sizes. Send nothing and delete nothing.
    #[arg(long)]
    pub dry_run: bool,

    /// Delete each .map file after the server stores its group (HTTP 201). The JS files stay.
    #[arg(long)]
    pub delete_after: bool,
}

/// The state of one group or one file in `data`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Planned,
    Uploaded,
    Failed,
    NotSent,
}

impl Status {
    const fn text(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Uploaded => "uploaded",
            Self::Failed => "failed",
            Self::NotSent => "not_sent",
        }
    }
}

/// The result of each group and each file.
struct Report {
    release: Value,
    groups: Vec<(Status, Option<&'static str>)>,
    maps: Vec<Value>,
    deleted: Vec<bool>,
    errors: Vec<Error>,
}

/// Runs the command. The data is `{release, dry_run, files, groups}`.
pub async fn run(args: &UploadArgs, context: &Context) -> Result<Reply, Error> {
    local::check_release(&args.release)?;
    let limits = Limits::from_env();
    let scan = local::scan(&args.paths, &args.url_prefix, limits)?;
    let messages = context.output.messages();
    for warning in &scan.warnings {
        messages.warn(warning);
    }
    let groups = local::plan(&scan.files, limits);
    let mut report = Report {
        release: json!({ "id": null, "version": args.release }),
        groups: vec![(Status::Planned, None); groups.len()],
        maps: vec![Value::Null; scan.files.len()],
        deleted: vec![false; scan.files.len()],
        errors: Vec::new(),
    };

    if !args.dry_run {
        let settings = context.settings()?;
        let client = context.client_with(&settings)?;
        let wanted = projects::wanted(None, &settings)?;
        let project = projects::resolve(&client, &wanted).await?;
        send_groups(&client, &project, args, &scan.files, &groups, messages, &mut report).await;
    }

    let data = data(args, &scan.files, &groups, &report);
    let text = text(args, &scan.files, &groups, &report);
    if report.errors.is_empty() {
        Ok(Reply::Text { data, text })
    } else {
        Ok(Reply::Partial {
            data,
            text,
            errors: report.errors,
        })
    }
}

/// Sends each group in order and records the result in `report`.
async fn send_groups(
    client: &Client,
    project: &Project,
    args: &UploadArgs,
    files: &[MapFile],
    groups: &[Group],
    messages: Messages,
    report: &mut Report,
) {
    let path = project.path("/source-maps");
    let mut stopped = false;
    for (index, group) in groups.iter().enumerate() {
        let number = index + 1;
        if stopped {
            report.groups[index] = (Status::NotSent, Some("not_sent"));
            continue;
        }
        messages.info(&format!(
            "Uploading group {number} of {}: {} maps, {}.",
            groups.len(),
            group.files.len(),
            human_size(group.bytes)
        ));
        let result = client
            .send_form(&path, async || form(&args.release, group, files).await)
            .await
            .and_then(|response| match response.status {
                201 => Ok(response.json()),
                status => Err(Error::new(
                    Kind::Unexpected,
                    format!("The server answered the upload with HTTP {status}, not 201."),
                    "Check that --url is a Mothtrap instance. Then report this problem to the administrator.",
                )
                .with_code("unexpected_status")),
            });
        match result {
            Ok(body) => {
                stored(&body, group, files, report);
                report.groups[index] = (Status::Uploaded, None);
                if args.delete_after {
                    delete_maps(number, group, files, report);
                }
            }
            Err(error) => {
                let error = match error.code() {
                    "request_too_large" => too_large(group),
                    _ => project.map_error(error),
                };
                stopped = error.kind() != Kind::Validation;
                report.groups[index] = (Status::Failed, Some(error.code()));
                report.errors.push(error.with_subject(&format!("Group {number}")));
            }
        }
    }
}

/// The form of one group: `release`, `url_prefix`, then one `files[]` part
/// for each map. Each part streams its map from the disk.
async fn form(release: &str, group: &Group, files: &[MapFile]) -> Result<Form, Error> {
    let mut form = Form::new()
        .text("release", release.to_owned())
        .text("url_prefix", group.url_prefix.clone());
    for &index in &group.files {
        let file = &files[index];
        let part = Part::file(&file.path)
            .await
            .map_err(|error| {
                Error::file(
                    "cannot_read_map",
                    format!("The CLI cannot read {} ({error}).", file.path.display()),
                    "Check that the build did not remove the map. Then run the command again.",
                )
            })?
            .file_name(file.upload_name.clone())
            .mime_str("application/json")
            .map_err(|error| {
                Error::new(
                    Kind::Unexpected,
                    format!("The CLI cannot make the upload part ({error})."),
                    "Report this problem to the Mothtrap CLI project.",
                )
            })?;
        form = form.part("files[]", part);
    }
    Ok(form)
}

/// Records the `201` answer of a group: the release and the stored map of
/// each file, by name.
fn stored(body: &Value, group: &Group, files: &[MapFile], report: &mut Report) {
    let data = &body["data"];
    if data["release"].is_object() {
        report.release = json!({ "id": data["release"]["id"], "version": data["release"]["version"] });
    }
    let maps = data["files"].as_array().map(Vec::as_slice).unwrap_or_default();
    for &index in &group.files {
        if let Some(map) = maps.iter().find(|map| map["name"] == files[index].name.as_str()) {
            report.maps[index] = map.clone();
        }
    }
}

/// Removes the maps of a group that the server stored. A map that the CLI
/// cannot remove gives an error, and the other maps still go.
fn delete_maps(number: usize, group: &Group, files: &[MapFile], report: &mut Report) {
    for &index in &group.files {
        let file = &files[index];
        match std::fs::remove_file(&file.path) {
            Ok(()) => report.deleted[index] = true,
            Err(error) => report.errors.push(
                Error::file(
                    "cannot_delete_map",
                    format!(
                        "The server stored {}, but the CLI cannot delete the file ({error}).",
                        file.path.display()
                    ),
                    "Delete the .map file before the deploy, so that the web server does not serve it.",
                )
                .with_subject(&format!("Group {number}")),
            ),
        }
    }
}

/// The error of a `413` for one group, with the limits and the fix.
fn too_large(group: &Group) -> Error {
    Error::new(
        Kind::Validation,
        format!(
            "The server refused the request as too large (HTTP 413): {} maps, {}. Mothtrap takes at most {SERVER_REQUEST_MIB} MiB in one request, and the CLI sends at most {}.",
            group.files.len(),
            human_size(group.bytes),
            human_size(local::GROUP_BYTES)
        ),
        format!(
            "Set the body limit of the web server or proxy in front of Mothtrap to {SERVER_REQUEST_MIB} MiB or more, for example client_max_body_size {SERVER_REQUEST_MIB}m in nginx. Then run the command again."
        ),
    )
    .with_code("request_too_large")
}

/// The `data` of the envelope.
fn data(args: &UploadArgs, files: &[MapFile], groups: &[Group], report: &Report) -> Value {
    let mut group_of = vec![0; files.len()];
    for (index, group) in groups.iter().enumerate() {
        for &file in &group.files {
            group_of[file] = index;
        }
    }
    let file_items: Vec<Value> = files
        .iter()
        .enumerate()
        .map(|(index, file)| {
            let group = group_of[index];
            let mut item = Map::new();
            item.insert("path".to_owned(), json!(file.path.display().to_string()));
            item.insert(
                "js_file".to_owned(),
                json!(file.js_file.as_ref().map(|js| js.display().to_string())),
            );
            item.insert("name".to_owned(), json!(file.name));
            item.insert("source_file".to_owned(), json!(file.source_file));
            item.insert("size".to_owned(), json!(file.size));
            item.insert("group".to_owned(), json!(group + 1));
            item.insert("status".to_owned(), json!(report.groups[group].0.text()));
            item.insert("deleted".to_owned(), json!(report.deleted[index]));
            item.insert("map".to_owned(), report.maps[index].clone());
            Value::Object(item)
        })
        .collect();
    let group_items: Vec<Value> = groups
        .iter()
        .enumerate()
        .map(|(index, group)| {
            let (status, error) = report.groups[index];
            json!({
                "group": index + 1,
                "url_prefix": group.url_prefix,
                "files": group.files.len(),
                "bytes": group.bytes,
                "status": status.text(),
                "error": error,
            })
        })
        .collect();
    json!({
        "release": report.release,
        "dry_run": args.dry_run,
        "files": file_items,
        "groups": group_items,
    })
}

/// The text for a person: one line for the release, then each group with
/// its maps.
fn text(args: &UploadArgs, files: &[MapFile], groups: &[Group], report: &Report) -> String {
    let total: u64 = files.iter().map(|file| file.size).sum();
    let size = format!(
        "{} in {}, {}",
        count(files.len(), "map"),
        count(groups.len(), "group"),
        human_size(total)
    );
    let mut lines = vec![if args.dry_run {
        format!("Dry run for release {}: {size}. The CLI sent nothing.", args.release)
    } else {
        let uploaded = report
            .groups
            .iter()
            .zip(groups)
            .filter(|((status, _), _)| *status == Status::Uploaded)
            .map(|(_, group)| group.files.len())
            .sum::<usize>();
        format!(
            "Release {}: {uploaded} of {} uploaded ({size}).",
            args.release,
            count(files.len(), "map")
        )
    }];
    for (index, group) in groups.iter().enumerate() {
        lines.push(format!(
            "Group {}: {}, {}, {}, {}",
            index + 1,
            group.url_prefix,
            count(group.files.len(), "map"),
            human_size(group.bytes),
            report.groups[index].0.text()
        ));
        for &file in &group.files {
            let map = &files[file];
            let deleted = if report.deleted[file] { ", deleted" } else { "" };
            lines.push(format!(
                "  {} -> {} ({}{deleted})",
                map.path.display(),
                map.name,
                human_size(map.size)
            ));
        }
    }
    lines.join("\n")
}

/// The count and the noun, with an "s" for a count other than 1.
fn count(number: usize, noun: &str) -> String {
    if number == 1 {
        format!("1 {noun}")
    } else {
        format!("{number} {noun}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(dry_run: bool) -> UploadArgs {
        UploadArgs {
            paths: vec![PathBuf::from("dist")],
            release: "shop@2.4.1".to_owned(),
            url_prefix: DEFAULT_URL_PREFIX.to_owned(),
            dry_run,
            delete_after: false,
        }
    }

    fn map(prefix: &str, name: &str, size: u64) -> MapFile {
        MapFile {
            path: PathBuf::from(format!("dist/{}{name}", prefix.trim_start_matches("~/"))),
            js_file: Some(PathBuf::from(format!("dist/{name}").trim_end_matches(".map"))),
            upload_name: name.to_owned(),
            url_prefix: prefix.to_owned(),
            name: format!("{prefix}{name}"),
            source_file: format!("{prefix}{}", name.trim_end_matches(".map")),
            size,
        }
    }

    fn files() -> Vec<MapFile> {
        vec![
            map("~/", "app.js.map", 90),
            map("~/", "vendor.js.map", 2048),
            map("~/chunks/", "lazy.js.map", 3 * 1024 * 1024),
        ]
    }

    fn report(groups: Vec<(Status, Option<&'static str>)>, deleted: Vec<bool>) -> Report {
        Report {
            release: json!({"id": null, "version": "shop@2.4.1"}),
            groups,
            maps: vec![Value::Null; 3],
            deleted,
            errors: Vec::new(),
        }
    }

    #[test]
    fn the_dry_run_text_lists_the_groups_the_files_and_the_sizes() {
        let files = files();
        let groups = local::plan(&files, Limits::default());
        let report = report(vec![(Status::Planned, None); 2], vec![false; 3]);

        insta::assert_snapshot!(text(&args(true), &files, &groups, &report));
    }

    #[test]
    fn the_upload_text_counts_the_uploaded_maps_and_marks_the_deleted_maps() {
        let files = files();
        let groups = local::plan(&files, Limits::default());
        let report = report(
            vec![(Status::Uploaded, None), (Status::Failed, Some("validation_failed"))],
            vec![true, true, false],
        );

        insta::assert_snapshot!(text(&args(false), &files, &groups, &report));
    }

    #[test]
    fn the_413_error_names_the_limits_and_the_fix() {
        let files = files();
        let groups = local::plan(&files, Limits::default());

        let error = too_large(&groups[0]);

        assert_eq!(error.exit_code(), 20);
        assert_eq!(error.code(), "request_too_large");
        assert!(error.message().contains("HTTP 413"), "{}", error.message());
        assert!(error.message().contains("50 MiB"), "{}", error.message());
        assert!(error.fix().contains("client_max_body_size 50m"), "{}", error.fix());
    }
}
