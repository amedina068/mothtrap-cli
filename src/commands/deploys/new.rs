//! `mothtrap deploys new --release <VERSION> --env <ENV>`: record a deploy
//! of a release.
//!
//! - The commit and the repository come from the flags, the CI env or git
//!   (see [`super::git`]).
//! - The `id` of the body makes a retry safe. With no `--id`, the CLI makes
//!   a UUID v4 for the run. Each try of the run sends the same id, and the
//!   result shows it, so a CI job can run the command again with `--id`.
//! - `--dry-run` prints the request and sends nothing. It needs no token.
//! - A `404` means an unknown project or a server older than v0.7.0. The
//!   `Mothtrap-Version` header, else `GET /api/v1/me`, tells them apart.

use std::fmt::Write as _;

use clap::Args;
use clap::builder::NonEmptyStringValueParser;
use reqwest::Method;
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Map, Value, json};

use super::git::{self, Detected, Found, Source, SystemGit};
use crate::client::{API_PREFIX, Client, path_segment};
use crate::commands::issues::one_line;
use crate::commands::me::{self, MIN_SERVER_VERSION};
use crate::commands::projects::{self, Project};
use crate::commands::releases::WRITE_ABILITY;
use crate::commands::sourcemaps::local::check_release;
use crate::commands::{Context, Reply};
use crate::error::{Error, Kind};
use crate::registry::Meta;

/// The registry entry of `mothtrap deploys new`.
pub const META: Meta = Meta {
    path: &["deploys", "new"],
    examples: &[
        "mothtrap deploys new --release \"$GITHUB_SHA\" --env production",
        "mothtrap deploys new --release shop@2.4.1 --env staging --project 3 --dry-run",
        "mothtrap deploys new --release shop@2.4.1 --env production --id 5d6e7f80-9a1b-4c2d-8e3f-4a5b6c7d8e9f --name \"forge #123\"",
    ],
    endpoint: Some(
        "POST /api/v1/projects/{project}/releases/{version}/deploys (JSON: id, environment, commit{sha, repository}, name, url, started_at, finished_at). The CLI URL-encodes the version. The server creates the release if it does not exist.",
    ),
    ability: Some(WRITE_ABILITY),
    data: concat!(
        "{deploy{id, client_id, release, environment, deployed_at, started_at, finished_at, ",
        "commit{sha, repository, url}, name, url}, created, client_id, dry_run, ",
        "sources{commit, repository}, request{method, path, body}}"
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
    ],
    writes: true,
    needs_person: false,
};

/// The flag of each field of the body, for the items of a `422`.
const FIELD_FLAGS: &[(&str, &str)] = &[
    ("version", "--release"),
    ("environment", "--env"),
    ("commit", "--commit"),
    ("commit.sha", "--commit"),
    ("commit.repository", "--repository"),
    ("name", "--name"),
    ("url", "--deploy-url"),
    ("started_at", "--started-at"),
    ("finished_at", "--finished-at"),
    ("id", "--id"),
];

/// The arguments of `mothtrap deploys new`. The project comes from the
/// global `--project` flag, `MOTHTRAP_PROJECT` or `.mothtrap.json`.
#[derive(Debug, Clone, Args)]
#[expect(
    clippy::doc_markdown,
    reason = "The doc comments are the help text, and the terminal shows backticks as they are."
)]
pub struct NewArgs {
    /// The release of the deploy. It must be the release that the SDK sends, for example the commit SHA. The server creates the release if it does not exist.
    #[arg(long, value_name = "VERSION")]
    pub release: String,

    /// The environment of the deploy, for example production. 1 to 64 characters.
    #[arg(long = "env", value_name = "ENV", value_parser = NonEmptyStringValueParser::new())]
    pub environment: String,

    /// The commit SHA of the deploy: 7 to 40 hex characters. Default: the CI env (GITHUB_SHA, CI_COMMIT_SHA), then git rev-parse HEAD.
    #[arg(long, value_name = "SHA")]
    pub commit: Option<String>,

    /// The repository as owner/name. Default: the CI env (GITHUB_REPOSITORY, CI_PROJECT_PATH), then the origin remote of git.
    #[arg(long, value_name = "OWNER/NAME")]
    pub repository: Option<String>,

    /// A name for the deploy, for example the CI job. 1 to 200 characters.
    #[arg(long, value_name = "NAME")]
    pub name: Option<String>,

    /// A link to the deploy, for example the CI run: an http or https URL. The global --url flag is the instance URL.
    #[arg(long = "deploy-url", value_name = "URL")]
    pub deploy_url: Option<String>,

    /// The start time of the deploy in RFC 3339, for example 2026-12-19T10:00:00Z.
    #[arg(long, value_name = "TIME")]
    pub started_at: Option<String>,

    /// The end time of the deploy in RFC 3339. The server uses it as the deploy time.
    #[arg(long, value_name = "TIME")]
    pub finished_at: Option<String>,

    /// The id of the deploy: a UUID. Default: a new UUID v4. A second request with the same id records no second deploy.
    #[arg(long, value_name = "UUID")]
    pub id: Option<String>,

    /// Print the request (the method, the path and the body) and send nothing. It needs no URL and no token.
    #[arg(long)]
    pub dry_run: bool,
}

/// Runs the command. The data is `{deploy, created, client_id, dry_run,
/// sources, request}`. After a failed request, the reply is partial: `data`
/// has the id with a null `deploy`, and `errors` has the error.
pub async fn run(args: &NewArgs, context: &Context) -> Result<Reply, Error> {
    check_release(&args.release)?;
    let settings = context.settings()?;
    let wanted = projects::wanted(None, &settings)?;
    let env = |name: &str| std::env::var(name).ok();
    let detected = git::detect(args.commit.as_deref(), args.repository.as_deref(), &env, &SystemGit);
    let messages = context.output.messages();
    for warning in &detected.warnings {
        messages.warn(warning);
    }
    let (sha, repository) = commit_parts(detected)?;
    let client_id = match &args.id {
        Some(id) => id.clone(),
        None => new_uuid()?,
    };
    let body = body(args, &client_id, sha.as_ref(), repository.as_ref());
    let sources = json!({
        "commit": sha.as_ref().map(|found| found.source.name()),
        "repository": repository.as_ref().map(|found| found.source.name()),
    });

    if args.dry_run {
        let path = deploy_path(&wanted, &args.release);
        let request = request(&path, &body);
        let text = dry_run_text(&request, &wanted);
        let data = data(Value::Null, Value::Null, &client_id, true, sources, request);
        return Ok(Reply::Text { data, text });
    }

    let client = context.client_with(&settings)?;
    let project = projects::resolve(&client, &wanted).await?;
    let path = project.path(&deploy_rest(&args.release));
    messages.info(&format!("Recording deploy {client_id}."));
    let response = match client.send(Method::POST, &path, Some(&body)).await {
        Ok(response) => response,
        Err(error) => {
            let error = match error.kind() {
                Kind::Validation => error.with_field_flags(FIELD_FLAGS),
                Kind::NotFound => missing_route_or_project(&client, &project, error, 404).await,
                _ if error.code() == "method_not_allowed" => {
                    missing_route_or_project(&client, &project, error, 405).await
                }
                _ => project.map_error(error),
            };
            // The data keeps the id, so that a CI job can retry with it.
            return Ok(Reply::Partial {
                data: data(
                    Value::Null,
                    Value::Null,
                    &client_id,
                    false,
                    sources,
                    request(&path, &body),
                ),
                text: format!(
                    "Deploy {client_id} failed. To retry with no second deploy, add --id {client_id} to the same command."
                ),
                errors: vec![error],
            });
        }
    };
    let created = response.status == 201;
    let mut answer = response.json();
    let deploy = answer.get_mut("data").map(Value::take).unwrap_or(Value::Null);
    if !deploy.is_object() {
        return Ok(Reply::Partial {
            data: data(
                Value::Null,
                Value::Null,
                &client_id,
                false,
                sources,
                request(&path, &body),
            ),
            text: String::new(),
            errors: vec![Error::new(
                Kind::Unexpected,
                format!("The answer of POST {path} has no deploy in \"data\"."),
                "Check that --url is a Mothtrap instance. Then report this problem to the administrator.",
            )],
        });
    }
    let text = recorded_text(&deploy, created, &client_id, &args.release);
    let data = data(
        deploy,
        json!(created),
        &client_id,
        false,
        sources,
        request(&path, &body),
    );
    Ok(Reply::Text { data, text })
}

/// The SHA and the repository to send. A repository needs a SHA, because
/// the server takes the repository only in `commit{sha, repository}`. A
/// repository from the env or from git with no SHA goes away. A repository
/// from the flag with no SHA is a usage error.
fn commit_parts(detected: Detected) -> Result<(Option<Found>, Option<Found>), Error> {
    match (detected.sha, detected.repository) {
        (None, Some(repository)) if repository.source == Source::Flag => Err(Error::usage(
            "repository_without_commit",
            "--repository needs a commit SHA, and the CLI found no commit.",
            "Pass --commit <SHA>, or run the command in the git repository of the deploy.",
        )),
        (None, Some(_)) => Ok((None, None)),
        (sha, repository) => Ok((sha, repository)),
    }
}

/// The JSON body. A field with no value is not in the body.
fn body(args: &NewArgs, client_id: &str, sha: Option<&Found>, repository: Option<&Found>) -> Value {
    let mut body = Map::new();
    body.insert("id".to_owned(), json!(client_id));
    body.insert("environment".to_owned(), json!(args.environment));
    if let Some(sha) = sha {
        let mut commit = Map::new();
        commit.insert("sha".to_owned(), json!(sha.value));
        if let Some(repository) = repository {
            commit.insert("repository".to_owned(), json!(repository.value));
        }
        body.insert("commit".to_owned(), Value::Object(commit));
    }
    for (key, value) in [
        ("name", &args.name),
        ("url", &args.deploy_url),
        ("started_at", &args.started_at),
        ("finished_at", &args.finished_at),
    ] {
        if let Some(value) = value {
            body.insert(key.to_owned(), json!(value));
        }
    }
    Value::Object(body)
}

/// The API path of the route, with the project and the version as path
/// segments.
fn deploy_path(project: &str, version: &str) -> String {
    format!("/projects/{}{}", path_segment(project), deploy_rest(version))
}

/// The part of the path after the project, with the version as one path
/// segment.
fn deploy_rest(version: &str) -> String {
    format!("/releases/{}/deploys", path_segment(version))
}

fn request(path: &str, body: &Value) -> Value {
    json!({"method": "POST", "path": format!("{API_PREFIX}{path}"), "body": body})
}

fn data(deploy: Value, created: Value, client_id: &str, dry_run: bool, sources: Value, request: Value) -> Value {
    let mut data = Map::new();
    data.insert("deploy".to_owned(), deploy);
    data.insert("created".to_owned(), created);
    data.insert("client_id".to_owned(), json!(client_id));
    data.insert("dry_run".to_owned(), json!(dry_run));
    data.insert("sources".to_owned(), sources);
    data.insert("request".to_owned(), request);
    Value::Object(data)
}

/// A new random UUID v4 in its text form.
fn new_uuid() -> Result<String, Error> {
    let mut bytes = [0_u8; 16];
    SystemRandom::new().fill(&mut bytes).map_err(|_| {
        Error::new(
            Kind::Unexpected,
            "The CLI cannot get random bytes for the deploy id.",
            "Pass --id with a UUID, for example the output of uuidgen.",
        )
    })?;
    bytes[6] = (bytes[6] & 0x0F) | 0x40;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;
    let mut text = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            text.push('-');
        }
        let _ = write!(text, "{byte:02x}");
    }
    Ok(text)
}

/// The error of a `404` or a `405` on the route. The route exists from
/// server v0.7.0 on.
///
/// 1. The `Mothtrap-Version` header of the answer gives the server version.
/// 2. With no header, `GET /api/v1/me` gives it. A `404` on `/me` means a
///    server older than v0.7.0.
///
/// An older server gives exit 33. A current server gives exit 21 for a
/// `404`, because then the project is not found.
async fn missing_route_or_project(client: &Client, project: &Project, error: Error, status: u16) -> Error {
    let header = client.server_version().map(str::to_owned);
    let version = match header {
        Some(version) => Some(version),
        None => {
            let fix = format!("Update the server to {MIN_SERVER_VERSION} or later.");
            match me::fetch(client, "deploys new", &fix).await {
                Ok(me) => me
                    .server_version
                    .or_else(|| me.data["server"]["version"].as_str().map(str::to_owned)),
                Err(me_error) if me_error.kind() == Kind::ServerTooOld => return server_too_old(None, status),
                Err(me_error) => return me_error,
            }
        }
    };
    match version.as_deref().and_then(me::is_current) {
        Some(false) => server_too_old(version.as_deref(), status),
        _ if status == 404 => project.not_found(),
        _ => error,
    }
}

/// The error of a server with no deploy route (exit 33).
fn server_too_old(version: Option<&str>, status: u16) -> Error {
    let found = match version {
        Some(version) => format!(" The server is Mothtrap {}.", one_line(version)),
        None => String::new(),
    };
    Error::new(
        Kind::ServerTooOld,
        format!(
            "The server has no deploy route (HTTP {status}).{found} deploys new needs Mothtrap server {MIN_SERVER_VERSION} or later."
        ),
        format!("Update the server to {MIN_SERVER_VERSION} or later."),
    )
}

/// The text of a dry run: the method and the path, then the body.
fn dry_run_text(request: &Value, project: &str) -> String {
    let body = serde_json::to_string_pretty(&request["body"]).unwrap_or_default();
    let mut text = format!(
        "Dry run. The CLI sent nothing.\n{} {}\n{body}",
        request["method"].as_str().unwrap_or_default(),
        request["path"].as_str().unwrap_or_default()
    );
    if !project.bytes().all(|byte| byte.is_ascii_digit()) {
        let _ = write!(
            text,
            "\n\nThe CLI puts the id of the project {} in the path before it sends the request.",
            one_line(project)
        );
    }
    text
}

/// The text after the server answer.
fn recorded_text(deploy: &Value, created: bool, client_id: &str, release: &str) -> String {
    let value = |key: &str| one_line(&crate::output::cell(&deploy[key]));
    let mut lines = vec![if created {
        format!(
            "Recorded deploy {client_id} of release {} to {}.",
            one_line(release),
            value("environment")
        )
    } else {
        format!("The server already had deploy {client_id}. It recorded nothing new.")
    }];
    lines.push(match &deploy["commit"] {
        Value::Object(commit) => match commit.get("repository").and_then(Value::as_str) {
            Some(repository) => format!(
                "Commit: {} in {}",
                one_line(&crate::output::cell(&commit["sha"])),
                one_line(repository)
            ),
            None => format!("Commit: {}", one_line(&crate::output::cell(&commit["sha"]))),
        },
        _ => "Commit: none".to_owned(),
    });
    lines.push(format!("Deploy time: {}", value("deployed_at")));
    lines.push(format!(
        "To retry with no second deploy, add --id {client_id} to the same command."
    ));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(value: &str, source: Source) -> Found {
        Found {
            value: value.to_owned(),
            source,
        }
    }

    #[test]
    fn a_new_id_is_a_uuid_v4() {
        let first = new_uuid().expect("an id");
        let second = new_uuid().expect("an id");

        assert_ne!(first, second);
        assert_eq!(first.len(), 36);
        let parts: Vec<&str> = first.split('-').collect();
        assert_eq!(
            parts.iter().map(|part| part.len()).collect::<Vec<_>>(),
            [8, 4, 4, 4, 12]
        );
        assert!(parts[2].starts_with('4'), "{first}");
        assert!(parts[3].starts_with(['8', '9', 'a', 'b']), "{first}");
    }

    #[test]
    fn the_path_encodes_the_version() {
        assert_eq!(
            deploy_path("3", "shop@1.0.0+build/7"),
            "/projects/3/releases/shop%401.0.0%2Bbuild%2F7/deploys"
        );
    }

    #[test]
    fn a_repository_needs_a_sha() {
        let flag = Detected {
            repository: Some(found("acme/shop", Source::Flag)),
            ..Detected::default()
        };
        let git = Detected {
            repository: Some(found("acme/shop", Source::Git)),
            ..Detected::default()
        };

        assert_eq!(
            commit_parts(flag).expect_err("a usage error").code(),
            "repository_without_commit"
        );
        assert_eq!(commit_parts(git).expect("no commit"), (None, None));
    }

    #[test]
    fn an_old_server_names_the_minimum_version() {
        let error = server_too_old(Some("0.6.0"), 404);

        assert_eq!(error.exit_code(), 33);
        assert!(error.message().contains("0.6.0"), "{}", error.message());
        assert!(error.message().contains(MIN_SERVER_VERSION), "{}", error.message());
    }

    #[test]
    fn the_dry_run_text_shows_the_method_the_path_and_the_body() {
        let request = request(
            &deploy_path("3", "shop@1.2.3"),
            &json!({"id": "5d6e", "environment": "staging"}),
        );

        let text = dry_run_text(&request, "3");
        let slug = dry_run_text(&request, "shop");

        assert!(text.starts_with("Dry run. The CLI sent nothing.\n"), "{text}");
        assert!(
            text.contains("POST /api/v1/projects/3/releases/shop%401.2.3/deploys\n"),
            "{text}"
        );
        assert!(text.contains("\"environment\": \"staging\""), "{text}");
        assert!(!text.contains("id of the project"), "{text}");
        assert!(slug.contains("id of the project shop"), "{slug}");
    }

    #[test]
    fn the_text_names_the_id_for_a_retry() {
        let deploy = json!({
            "environment": "production",
            "deployed_at": "2026-12-19T10:00:00Z",
            "commit": {"sha": "a1b2c3d", "repository": "acme/shop"},
        });

        let created = recorded_text(&deploy, true, "5d6e", "shop@1.0");
        let replay = recorded_text(&deploy, false, "5d6e", "shop@1.0");

        assert!(
            created.starts_with("Recorded deploy 5d6e of release shop@1.0 to production."),
            "{created}"
        );
        assert!(created.contains("Commit: a1b2c3d in acme/shop"), "{created}");
        assert!(created.contains("--id 5d6e"), "{created}");
        assert!(replay.starts_with("The server already had deploy 5d6e."), "{replay}");
    }
}
