//! `mothtrap deploys new` against a fake Mothtrap server.

mod support;

use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};
use tempfile::TempDir;
use wiremock::matchers::{bearer_token, method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use support::{Cli, Run, TOKEN};

const SHA: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
const DEPLOY_ID: &str = "5d6e7f80-9a1b-4c2d-8e3f-4a5b6c7d8e9f";
const DEPLOY_PATH: &str = "/api/v1/projects/3/releases/shop%401.2.3/deploys";

/// Answers a deploy like the server: the status, and the deploy of the body
/// with the `id` of the body as `client_id`.
struct Records(u16);

impl Respond for Records {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body: Value = serde_json::from_slice(&request.body).expect("a JSON body");
        let commit = match &body["commit"] {
            Value::Null => Value::Null,
            commit => json!({"sha": commit["sha"], "repository": commit["repository"], "url": null}),
        };
        ResponseTemplate::new(self.0)
            .insert_header("mothtrap-version", "0.7.0")
            .set_body_json(json!({"data": {
                "id": 12,
                "client_id": body["id"],
                "release": "shop@1.2.3",
                "environment": body["environment"],
                "deployed_at": "2026-12-19T10:00:00Z",
                "started_at": body.get("started_at"),
                "finished_at": body.get("finished_at"),
                "commit": commit,
                "name": body.get("name"),
                "url": body.get("url"),
            }}))
    }
}

async fn mount(server: &MockServer, status: u16) {
    Mock::given(method("POST"))
        .and(path(DEPLOY_PATH))
        .and(bearer_token(TOKEN))
        .respond_with(Records(status))
        .mount(server)
        .await;
}

/// The bodies of the deploy requests that the server got.
async fn bodies(server: &MockServer) -> Vec<Value> {
    server
        .received_requests()
        .await
        .expect("the requests")
        .iter()
        .filter(|request| request.method.as_str() == "POST")
        .map(|request| serde_json::from_slice(&request.body).expect("a JSON body"))
        .collect()
}

fn deploy(server: &MockServer) -> Cli {
    Cli::new().server(&server.uri()).args([
        "deploys",
        "new",
        "--release",
        "shop@1.2.3",
        "--env",
        "production",
        "--project",
        "3",
    ])
}

fn ok_data(run: &Run) -> Value {
    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], true, "{envelope}");
    assert_eq!(envelope["command"], "client.deploys.new");
    envelope["data"].clone()
}

fn error_codes(run: &Run) -> Vec<String> {
    run.json()["errors"]
        .as_array()
        .expect("errors")
        .iter()
        .map(|item| item["code"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// True for the text form of a UUID v4.
fn is_uuid_v4(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    parts.iter().map(|part| part.len()).collect::<Vec<_>>() == [8, 4, 4, 4, 12]
        && text
            .bytes()
            .all(|byte| byte == b'-' || matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        && parts[2].starts_with('4')
        && parts[3].starts_with(['8', '9', 'a', 'b'])
}

/// Runs git in `dir` with no user or system config.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=QA",
            "-c",
            "user.email=qa@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// A git repository with one commit and the remote `origin` at `remote`. The
/// answer is the folder and the SHA of the commit.
fn repo(remote: &str) -> (TempDir, String) {
    let dir = TempDir::new().expect("a temp dir");
    git(dir.path(), &["init", "--quiet"]);
    git(dir.path(), &["commit", "--quiet", "--allow-empty", "-m", "first"]);
    git(dir.path(), &["remote", "add", "origin", remote]);
    let sha = git(dir.path(), &["rev-parse", "HEAD"]);
    (dir, sha)
}

/// A folder that is not in a git repository.
fn no_repo() -> TempDir {
    TempDir::new().expect("a temp dir")
}

/// Runs the CLI in `dir`. git does not look in the parent folders of `dir`.
fn in_folder(cli: Cli, dir: &Path) -> Cli {
    let parent = dir.parent().unwrap_or(dir).display().to_string();
    cli.cwd(dir).env("GIT_CEILING_DIRECTORIES", &parent)
}

#[tokio::test]
async fn each_flag_goes_into_the_body() {
    let server = MockServer::start().await;
    mount(&server, 201).await;

    let run = in_folder(deploy(&server), no_repo().path())
        .args([
            "--commit",
            SHA,
            "--repository",
            "acme/shop",
            "--name",
            "forge #123",
            "--deploy-url",
            "https://forge.example.com/deployments/123",
            "--started-at",
            "2026-12-11T09:58:00Z",
            "--finished-at",
            "2026-12-11T09:59:30Z",
            "--id",
            DEPLOY_ID,
        ])
        .run()
        .await;

    let data = ok_data(&run);
    assert_eq!(
        bodies(&server).await,
        [json!({
            "id": DEPLOY_ID,
            "environment": "production",
            "commit": {"sha": SHA, "repository": "acme/shop"},
            "name": "forge #123",
            "url": "https://forge.example.com/deployments/123",
            "started_at": "2026-12-11T09:58:00Z",
            "finished_at": "2026-12-11T09:59:30Z",
        })]
    );
    assert_eq!(data["created"], true);
    assert_eq!(data["client_id"], DEPLOY_ID);
    assert_eq!(data["dry_run"], false);
    assert_eq!(data["deploy"]["id"], 12);
    assert_eq!(data["deploy"]["client_id"], DEPLOY_ID);
    assert_eq!(data["deploy"]["commit"]["sha"], SHA);
    assert_eq!(data["sources"], json!({"commit": "flag", "repository": "flag"}));
    assert_eq!(data["request"]["method"], "POST");
    assert_eq!(data["request"]["path"], DEPLOY_PATH);
}

#[tokio::test]
async fn git_gives_the_commit_and_the_repository_of_an_https_remote() {
    let server = MockServer::start().await;
    mount(&server, 201).await;
    let (dir, sha) = repo("https://github.com/acme/shop.git");

    let run = in_folder(deploy(&server), dir.path()).run().await;

    let data = ok_data(&run);
    let body = &bodies(&server).await[0];
    assert_eq!(body["commit"], json!({"sha": sha, "repository": "acme/shop"}));
    assert_eq!(data["sources"], json!({"commit": "git", "repository": "git"}));
}

#[tokio::test]
async fn git_gives_the_repository_of_an_ssh_remote_on_another_host() {
    let server = MockServer::start().await;
    mount(&server, 201).await;
    let (dir, sha) = repo("git@gitlab.example.com:acme/shop.git");

    let run = in_folder(deploy(&server), dir.path()).run().await;

    ok_data(&run);
    assert_eq!(
        bodies(&server).await[0]["commit"],
        json!({"sha": sha, "repository": "acme/shop"})
    );
}

#[tokio::test]
async fn a_remote_with_a_subgroup_sends_the_commit_with_no_repository() {
    let server = MockServer::start().await;
    mount(&server, 201).await;
    let (dir, sha) = repo("https://gitlab.example.com/acme/web/shop.git");

    let run = in_folder(deploy(&server), dir.path()).run().await;

    let data = ok_data(&run);
    assert_eq!(bodies(&server).await[0]["commit"], json!({"sha": sha}));
    assert_eq!(data["sources"]["repository"], Value::Null);
    assert!(run.stderr.contains("acme/web/shop"), "{}", run.stderr);
}

#[tokio::test]
async fn the_ci_env_wins_over_git() {
    let server = MockServer::start().await;
    mount(&server, 201).await;
    let (dir, _) = repo("https://github.com/acme/shop.git");

    let run = in_folder(deploy(&server), dir.path())
        .env("GITHUB_SHA", SHA)
        .env("GITHUB_REPOSITORY", "acme/storefront")
        .run()
        .await;

    let data = ok_data(&run);
    assert_eq!(
        bodies(&server).await[0]["commit"],
        json!({"sha": SHA, "repository": "acme/storefront"})
    );
    assert_eq!(
        data["sources"],
        json!({"commit": "GITHUB_SHA", "repository": "GITHUB_REPOSITORY"})
    );
}

#[tokio::test]
async fn the_gitlab_ci_env_works_with_no_git() {
    let server = MockServer::start().await;
    mount(&server, 201).await;

    let run = in_folder(deploy(&server), no_repo().path())
        .env("CI_COMMIT_SHA", SHA)
        .env("CI_PROJECT_PATH", "acme/shop")
        .run()
        .await;

    ok_data(&run);
    assert_eq!(
        bodies(&server).await[0]["commit"],
        json!({"sha": SHA, "repository": "acme/shop"})
    );
}

#[tokio::test]
async fn an_explicit_flag_wins_over_the_env_and_git() {
    let server = MockServer::start().await;
    mount(&server, 201).await;
    let (dir, _) = repo("https://github.com/acme/shop.git");

    let run = in_folder(deploy(&server), dir.path())
        .env("GITHUB_SHA", "ffffffffffffffffffffffffffffffffffffffff")
        .env("GITHUB_REPOSITORY", "acme/other")
        .args(["--commit", SHA, "--repository", "acme/flag"])
        .run()
        .await;

    ok_data(&run);
    assert_eq!(
        bodies(&server).await[0]["commit"],
        json!({"sha": SHA, "repository": "acme/flag"})
    );
}

#[tokio::test]
async fn one_flag_and_git_fill_the_commit_together() {
    let server = MockServer::start().await;
    mount(&server, 201).await;
    let (dir, sha) = repo("https://github.com/acme/shop.git");

    let run = in_folder(deploy(&server), dir.path())
        .args(["--repository", "acme/flag"])
        .run()
        .await;

    let data = ok_data(&run);
    assert_eq!(
        bodies(&server).await[0]["commit"],
        json!({"sha": sha, "repository": "acme/flag"})
    );
    assert_eq!(data["sources"], json!({"commit": "git", "repository": "flag"}));
}

#[tokio::test]
async fn a_folder_with_no_repository_sends_no_commit() {
    let server = MockServer::start().await;
    mount(&server, 201).await;

    let run = in_folder(deploy(&server), no_repo().path()).run().await;

    let data = ok_data(&run);
    let body = &bodies(&server).await[0];
    assert!(body.get("commit").is_none(), "{body}");
    assert_eq!(data["sources"], json!({"commit": null, "repository": null}));
}

#[tokio::test]
async fn a_computer_with_no_git_sends_no_commit() {
    let server = MockServer::start().await;
    mount(&server, 201).await;
    let (dir, _) = repo("https://github.com/acme/shop.git");
    let empty = TempDir::new().expect("a temp dir");

    let run = in_folder(deploy(&server), dir.path())
        .env("PATH", &empty.path().display().to_string())
        .run()
        .await;

    ok_data(&run);
    assert!(bodies(&server).await[0].get("commit").is_none());
}

#[tokio::test]
async fn a_repository_with_no_commit_sha_is_a_usage_error() {
    let server = MockServer::start().await;
    mount(&server, 201).await;

    let run = in_folder(deploy(&server), no_repo().path())
        .args(["--repository", "acme/shop"])
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
    assert_eq!(error_codes(&run), ["repository_without_commit"]);
    assert_eq!(bodies(&server).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_retry_after_429_sends_the_same_id() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(DEPLOY_PATH))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "0"))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    mount(&server, 201).await;

    let run = in_folder(deploy(&server), no_repo().path()).run().await;

    let data = ok_data(&run);
    let bodies = bodies(&server).await;
    assert_eq!(bodies.len(), 2, "{bodies:?}");
    let id = bodies[0]["id"].as_str().expect("an id");
    assert!(is_uuid_v4(id), "{id}");
    assert_eq!(bodies[1]["id"], id);
    assert_eq!(data["client_id"], id);
}

#[tokio::test]
async fn a_server_error_keeps_the_id_for_a_retry() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(DEPLOY_PATH))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    let run = in_folder(deploy(&server), no_repo().path()).run().await;

    assert_eq!(run.code, Some(30), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], false);
    assert_eq!(envelope["errors"][0]["code"], "server_error");
    let sent = &bodies(&server).await[0];
    assert_eq!(envelope["data"]["client_id"], sent["id"], "{envelope}");
}

#[tokio::test]
async fn each_run_with_no_id_gets_a_new_id() {
    let server = MockServer::start().await;
    mount(&server, 201).await;
    let dir = no_repo();

    ok_data(&in_folder(deploy(&server), dir.path()).run().await);
    ok_data(&in_folder(deploy(&server), dir.path()).run().await);

    let bodies = bodies(&server).await;
    assert_ne!(bodies[0]["id"], bodies[1]["id"]);
}

#[tokio::test]
async fn a_dry_run_prints_the_request_and_needs_no_token() {
    let dir = no_repo();
    let run = in_folder(Cli::new(), dir.path())
        .args([
            "deploys",
            "new",
            "--release",
            "shop@1.2.3",
            "--env",
            "staging",
            "--commit",
            SHA,
            "--project",
            "3",
            "--dry-run",
        ])
        .run()
        .await;

    let data = ok_data(&run);
    assert_eq!(data["dry_run"], true);
    assert_eq!(data["deploy"], Value::Null);
    assert_eq!(data["created"], Value::Null);
    let id = data["client_id"].as_str().expect("an id");
    assert!(is_uuid_v4(id), "{id}");
    assert_eq!(
        data["request"],
        json!({
            "method": "POST",
            "path": DEPLOY_PATH,
            "body": {"id": id, "environment": "staging", "commit": {"sha": SHA}},
        })
    );
}

#[tokio::test]
async fn a_replay_with_the_same_id_answers_200_and_created_false() {
    let server = MockServer::start().await;
    mount(&server, 200).await;

    let run = in_folder(deploy(&server), no_repo().path())
        .args(["--id", DEPLOY_ID])
        .run()
        .await;

    let data = ok_data(&run);
    assert_eq!(data["created"], false);
    assert_eq!(data["client_id"], DEPLOY_ID);
    assert_eq!(data["deploy"]["client_id"], DEPLOY_ID);
}

#[tokio::test]
async fn a_422_gives_one_item_for_each_field_with_the_flag() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(DEPLOY_PATH))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({
            "message": "The given data was invalid.",
            "errors": {
                "commit.sha": ["Give the commit SHA: 7 to 40 hex characters."],
                "started_at": ["Give an RFC 3339 time, for example 2026-12-19T10:00:00Z, or leave it out."],
            },
        })))
        .mount(&server)
        .await;

    let run = in_folder(deploy(&server), no_repo().path())
        .args(["--commit", "HEAD", "--started-at", "yesterday"])
        .run()
        .await;

    assert_eq!(run.code, Some(20), "{run:?}");
    let envelope = run.json();
    let messages: Vec<&str> = envelope["errors"]
        .as_array()
        .expect("errors")
        .iter()
        .filter_map(|item| item["message"].as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "commit.sha (--commit): Give the commit SHA: 7 to 40 hex characters.",
            "started_at (--started-at): Give an RFC 3339 time, for example 2026-12-19T10:00:00Z, or leave it out.",
        ]
    );
}

#[tokio::test]
async fn a_403_names_the_releases_write_ability() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(DEPLOY_PATH))
        .respond_with(
            ResponseTemplate::new(403)
                .set_body_json(json!({"message": "This token does not have the releases:write ability."})),
        )
        .mount(&server)
        .await;

    let run = in_folder(deploy(&server), no_repo().path()).run().await;

    assert_eq!(run.code, Some(12), "{run:?}");
    let envelope = run.json();
    assert!(
        envelope["errors"][0]["fix"]
            .as_str()
            .unwrap_or_default()
            .contains("releases:write"),
        "{envelope}"
    );
}

async fn mount_not_found(server: &MockServer, status: u16, version: Option<&str>) {
    let mut answer = ResponseTemplate::new(status).set_body_json(json!({"message": "Not Found."}));
    if let Some(version) = version {
        answer = answer.insert_header("mothtrap-version", version);
    }
    Mock::given(method("POST"))
        .and(path(DEPLOY_PATH))
        .respond_with(answer)
        .mount(server)
        .await;
}

async fn mount_me(server: &MockServer, status: u16) {
    let answer = if status == 200 {
        ResponseTemplate::new(200).set_body_json(json!({"data": {
            "user": {"id": 7, "name": "Ana", "email": "ana@example.com"},
            "organizations": [],
            "token": {"id": 1, "name": "ci", "abilities": ["releases:write"], "expires_at": null, "last_used_at": null},
            "server": {"version": "0.7.0", "protocol": "1.2"},
        }}))
    } else {
        ResponseTemplate::new(status)
    };
    Mock::given(method("GET"))
        .and(path("/api/v1/me"))
        .respond_with(answer)
        .mount(server)
        .await;
}

#[tokio::test]
async fn a_404_from_a_server_with_no_me_route_exits_33() {
    let server = MockServer::start().await;
    mount_not_found(&server, 404, None).await;
    mount_me(&server, 404).await;

    let run = in_folder(deploy(&server), no_repo().path()).run().await;

    assert_eq!(run.code, Some(33), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], false);
    assert_eq!(envelope["errors"][0]["code"], "server_too_old");
    assert!(
        is_uuid_v4(envelope["data"]["client_id"].as_str().unwrap_or_default()),
        "{envelope}"
    );
    assert_eq!(envelope["data"]["deploy"], Value::Null);
    assert!(
        envelope["errors"][0]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("v0.7.0"),
        "{envelope}"
    );
}

#[tokio::test]
async fn a_405_from_an_old_server_exits_33() {
    let server = MockServer::start().await;
    mount_not_found(&server, 405, None).await;
    mount_me(&server, 404).await;

    let run = in_folder(deploy(&server), no_repo().path()).run().await;

    assert_eq!(run.code, Some(33), "{run:?}");
}

#[tokio::test]
async fn a_404_with_an_old_version_header_exits_33_with_no_me_call() {
    let server = MockServer::start().await;
    mount_not_found(&server, 404, Some("0.6.9")).await;

    let run = in_folder(deploy(&server), no_repo().path()).run().await;

    assert_eq!(run.code, Some(33), "{run:?}");
    let message = run.json()["errors"][0]["message"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(message.contains("0.6.9"), "{message}");
    let requests = server.received_requests().await.expect("the requests");
    assert!(requests.iter().all(|request| request.url.path() != "/api/v1/me"));
}

#[tokio::test]
async fn a_404_with_a_current_version_header_is_a_missing_project() {
    let server = MockServer::start().await;
    mount_not_found(&server, 404, Some("0.7.0")).await;

    let run = in_folder(deploy(&server), no_repo().path()).run().await;

    assert_eq!(run.code, Some(21), "{run:?}");
    assert_eq!(error_codes(&run), ["project_not_found"]);
}

#[tokio::test]
async fn a_404_with_no_header_and_a_current_me_is_a_missing_project() {
    let server = MockServer::start().await;
    mount_not_found(&server, 404, None).await;
    mount_me(&server, 200).await;

    let run = in_folder(deploy(&server), no_repo().path()).run().await;

    assert_eq!(run.code, Some(21), "{run:?}");
    assert_eq!(error_codes(&run), ["project_not_found"]);
}

#[tokio::test]
async fn the_version_is_url_encoded_in_the_path() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/projects/3/releases/shop%401.0.0%2Bbuild%2F7/deploys"))
        .respond_with(Records(201))
        .mount(&server)
        .await;

    let run = in_folder(Cli::new().server(&server.uri()), no_repo().path())
        .args([
            "deploys",
            "new",
            "--release",
            "shop@1.0.0+build/7",
            "--env",
            "production",
            "--project",
            "3",
        ])
        .run()
        .await;

    ok_data(&run);
}

#[tokio::test]
async fn no_project_exits_22() {
    let run = in_folder(Cli::new(), no_repo().path())
        .args([
            "deploys",
            "new",
            "--release",
            "1.0.0",
            "--env",
            "production",
            "--dry-run",
        ])
        .run()
        .await;

    assert_eq!(run.code, Some(22), "{run:?}");
}

#[tokio::test]
async fn no_environment_is_a_usage_error() {
    let run = Cli::new()
        .args(["deploys", "new", "--release", "1.0.0", "--project", "3"])
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
}
