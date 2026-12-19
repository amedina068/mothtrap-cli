//! `mothtrap projects list` and `mothtrap projects show` against a fake
//! Mothtrap server.

mod support;

use std::fs;

use serde_json::{Value, json};
use wiremock::matchers::{bearer_token, method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, ResponseTemplate};

use support::{Cli, TOKEN};

fn project(id: u64, organization_id: u64, slug: &str) -> Value {
    json!({
        "id": id,
        "organization_id": organization_id,
        "name": format!("Project {slug}"),
        "slug": slug,
        "platform": "laravel",
        "event_retention_days": 90,
        "rate_limit_per_minute": null,
        "grouping_version": 2,
        "created_at": "2026-12-01T10:00:00Z",
    })
}

fn page(items: &[Value], next_cursor: Option<&str>) -> Value {
    json!({
        "data": items,
        "meta": {
            "per_page": 25,
            "total": null,
            "next_cursor": next_cursor,
            "prev_cursor": null,
            "from": null,
            "to": null,
        },
    })
}

/// The answer of `GET /projects/{id}`: the project fields and `connection`.
fn detail(id: u64, organization_id: u64, slug: &str) -> Value {
    let mut body = project(id, organization_id, slug);
    let mothtrap = json!({
        "url": "https://errors.example.com",
        "server_key": null,
        "server_key_hint": "mts_••••••••••••••••••••••••••••abcd",
        "browser_key": "mtp_public_browser_key",
        "browser_key_allowed_origins": ["https://shop.example.com"],
    });
    body["connection"] = json!({
        "id": id,
        "name": format!("Project {slug}"),
        "slug": slug,
        "dsn": null,
        "rollbar": {
            "endpoint": "https://errors.example.com/api/1/",
            "item_url": "https://errors.example.com/api/1/item/",
            "access_token": "abcd••••••••••••••••••••••••••••",
            "access_token_masked": true,
        },
        "mothtrap": mothtrap,
        "rustybar": mothtrap,
    });
    json!({ "data": body })
}

fn ok(body: &Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

/// A server with two pages of projects: `alpha` and `beta` on page 1,
/// `gamma` and `delta` on page 2.
async fn two_pages() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects"))
        .and(query_param_is_missing("cursor"))
        .and(bearer_token(TOKEN))
        .respond_with(ok(&page(&[project(1, 1, "alpha"), project(2, 1, "beta")], Some("c2"))))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects"))
        .and(query_param("cursor", "c2"))
        .respond_with(ok(&page(&[project(3, 2, "gamma"), project(4, 2, "delta")], None)))
        .mount(&server)
        .await;
    server
}

async fn mount_detail(server: &MockServer, id: u64, organization_id: u64, slug: &str) {
    Mock::given(method("GET"))
        .and(path(format!("/api/v1/projects/{id}")))
        .and(bearer_token(TOKEN))
        .respond_with(ok(&detail(id, organization_id, slug)))
        .mount(server)
        .await;
}

fn slugs(data: &Value) -> Vec<&str> {
    data["items"]
        .as_array()
        .expect("items is a list")
        .iter()
        .filter_map(|item| item["slug"].as_str())
        .collect()
}

fn list_requests(requests: &[wiremock::Request]) -> usize {
    requests
        .iter()
        .filter(|request| request.url.path() == "/api/v1/projects")
        .count()
}

#[tokio::test]
async fn list_returns_the_first_page_and_its_cursor() {
    let server = two_pages().await;

    let run = Cli::new().server(&server.uri()).args(["projects", "list"]).run().await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], true);
    assert_eq!(envelope["command"], "client.projects.list");
    assert_eq!(slugs(&envelope["data"]), ["alpha", "beta"]);
    assert_eq!(envelope["data"]["next_cursor"], "c2");
    let requests = server.received_requests().await.expect("requests");
    assert_eq!(list_requests(&requests), 1);
}

#[tokio::test]
async fn list_all_follows_each_page() {
    let server = two_pages().await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "list", "--all"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let data = &run.json()["data"];
    assert_eq!(slugs(data), ["alpha", "beta", "gamma", "delta"]);
    assert_eq!(data["next_cursor"], Value::Null);
}

#[tokio::test]
async fn list_sends_the_limit_and_the_cursor() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects"))
        .and(query_param("per_page", "2"))
        .and(query_param("cursor", "c2"))
        .respond_with(ok(&page(&[project(3, 2, "gamma")], None)))
        .expect(1)
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "list", "--limit", "2", "--cursor", "c2"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(slugs(&run.json()["data"]), ["gamma"]);
}

#[tokio::test]
async fn list_refuses_a_limit_over_100() {
    let run = Cli::new()
        .env("MOTHTRAP_URL", "http://127.0.0.1:9")
        .env("MOTHTRAP_TOKEN", TOKEN)
        .args(["projects", "list", "--limit", "101"])
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
}

#[tokio::test]
async fn list_fields_keep_only_those_fields_of_each_item() {
    let server = two_pages().await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "list", "--fields", "id,slug"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(
        run.json()["data"],
        json!({"items": [{"id": 1, "slug": "alpha"}, {"id": 2, "slug": "beta"}], "next_cursor": "c2"})
    );
}

#[tokio::test]
async fn show_by_id_splits_the_project_and_the_connection() {
    let server = MockServer::start().await;
    mount_detail(&server, 3, 2, "gamma").await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "3"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["command"], "client.projects.show");
    let data = &envelope["data"];
    assert_eq!(data["project"]["id"], 3);
    assert_eq!(data["project"]["slug"], "gamma");
    assert!(data["project"].get("connection").is_none(), "{data}");
    assert_eq!(data["connection"]["mothtrap"]["url"], "https://errors.example.com");
    let requests = server.received_requests().await.expect("requests");
    assert_eq!(list_requests(&requests), 0, "an id needs no list lookup");
}

#[tokio::test]
async fn show_by_slug_finds_the_id_in_the_list() {
    let server = two_pages().await;
    mount_detail(&server, 3, 2, "gamma").await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "gamma"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(run.json()["data"]["project"]["id"], 3);
}

#[tokio::test]
async fn show_a_slug_with_no_match_exits_21() {
    let server = two_pages().await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "nope"])
        .run()
        .await;

    assert_eq!(run.code, Some(21), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "project_not_found");
    assert_eq!(error["next"], "mothtrap projects list");
}

#[tokio::test]
async fn show_an_id_with_no_project_exits_21() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/projects/99"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({"message": "Not Found."})))
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "99"])
        .run()
        .await;

    assert_eq!(run.code, Some(21), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "project_not_found");
    assert_eq!(error["next"], "mothtrap projects list");
}

#[tokio::test]
async fn show_a_slug_in_two_organizations_exits_2_with_the_choices() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/projects"))
        .respond_with(ok(&page(
            &[project(3, 1, "shop"), project(9, 2, "shop"), project(4, 1, "blog")],
            None,
        )))
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "shop"])
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
    let errors = run.json()["errors"].as_array().expect("errors").clone();
    assert_eq!(errors[0]["code"], "ambiguous_project");
    let next: Vec<&str> = errors.iter().filter_map(|error| error["next"].as_str()).collect();
    assert_eq!(next, ["mothtrap projects show 3", "mothtrap projects show 9"]);
}

#[tokio::test]
async fn show_uses_the_project_of_the_project_file() {
    let server = MockServer::start().await;
    mount_detail(&server, 3, 2, "gamma").await;
    let repo = tempfile::tempdir().expect("a temp dir");
    fs::write(repo.path().join(".mothtrap.json"), r#"{"project": "3"}"#).expect("write");

    let run = Cli::new()
        .server(&server.uri())
        .cwd(repo.path())
        .args(["projects", "show"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(run.json()["data"]["project"]["id"], 3);
}

#[tokio::test]
async fn show_takes_a_slug_from_the_project_file_and_the_env_wins() {
    let server = two_pages().await;
    mount_detail(&server, 2, 1, "beta").await;
    mount_detail(&server, 4, 2, "delta").await;
    let repo = tempfile::tempdir().expect("a temp dir");
    fs::write(repo.path().join(".mothtrap.json"), r#"{"project": "beta"}"#).expect("write");

    let from_file = Cli::new()
        .server(&server.uri())
        .cwd(repo.path())
        .args(["projects", "show"])
        .run()
        .await;
    let from_env = Cli::new()
        .server(&server.uri())
        .cwd(repo.path())
        .env("MOTHTRAP_PROJECT", "delta")
        .args(["projects", "show"])
        .run()
        .await;

    assert_eq!(from_file.json()["data"]["project"]["id"], 2, "{from_file:?}");
    assert_eq!(from_env.json()["data"]["project"]["id"], 4, "{from_env:?}");
}

#[tokio::test]
async fn show_with_no_project_exits_22() {
    let server = MockServer::start().await;

    let run = Cli::new().server(&server.uri()).args(["projects", "show"]).run().await;

    assert_eq!(run.code, Some(22), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "no_project");
    assert_eq!(error["next"], "mothtrap projects list");
}

#[tokio::test]
async fn show_fields_apply_to_the_project() {
    let server = MockServer::start().await;
    mount_detail(&server, 3, 2, "gamma").await;

    let only_project = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "3", "--fields", "id,slug"])
        .run()
        .await;
    let with_connection = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "3", "--fields", "id,connection"])
        .run()
        .await;

    assert_eq!(
        only_project.json()["data"],
        json!({"project": {"id": 3, "slug": "gamma"}})
    );
    let data = &with_connection.json()["data"];
    assert_eq!(data["project"], json!({"id": 3}));
    assert_eq!(data["connection"]["slug"], "gamma");
}

#[tokio::test]
async fn show_masks_a_full_server_token_unless_show_secret() {
    let server = MockServer::start().await;
    let mut body = detail(3, 2, "gamma");
    body["data"]["connection"]["rollbar"]["access_token"] = json!("0123456789abcdef0123456789abcdef");
    body["data"]["connection"]["rollbar"]["access_token_masked"] = json!(false);
    Mock::given(path("/api/v1/projects/3"))
        .respond_with(ok(&body))
        .mount(&server)
        .await;

    let masked = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "3"])
        .run()
        .await;
    let shown = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "3", "--show-secret"])
        .run()
        .await;

    let rollbar = &masked.json()["data"]["connection"]["rollbar"];
    assert_eq!(rollbar["access_token"], "0123••••••••••••••••••••••••••••");
    assert_eq!(rollbar["access_token_masked"], true);
    assert!(!masked.stdout.contains("456789abcdef"), "{}", masked.stdout);
    let rollbar = &shown.json()["data"]["connection"]["rollbar"];
    assert_eq!(rollbar["access_token"], "0123456789abcdef0123456789abcdef");
}

#[tokio::test]
async fn a_rejected_token_exits_11_and_a_missing_ability_exits_12() {
    let cases = [
        (401, json!({"message": "Unauthenticated."}), 11, "token_rejected"),
        (
            403,
            json!({"message": "This token does not have the projects:read ability."}),
            12,
            "missing_ability",
        ),
    ];
    for (status, body, exit_code, code) in cases {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(status).set_body_json(&body))
            .mount(&server)
            .await;

        for args in [
            vec!["projects", "list"],
            vec!["projects", "show", "3"],
            vec!["projects", "show", "gamma"],
        ] {
            let run = Cli::new().server(&server.uri()).args(args.clone()).run().await;

            assert_eq!(run.code, Some(exit_code), "HTTP {status} {args:?}: {run:?}");
            assert_eq!(run.json()["errors"][0]["code"], code, "HTTP {status} {args:?}");
        }
    }
}

#[tokio::test]
async fn no_token_exits_10() {
    let run = Cli::new()
        .env("MOTHTRAP_URL", "http://127.0.0.1:9")
        .args(["projects", "list"])
        .run()
        .await;

    assert_eq!(run.code, Some(10), "{run:?}");
}
