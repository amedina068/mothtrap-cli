//! `mothtrap projects list` and `mothtrap projects show` against a fake
//! Mothtrap server.

mod support;

use std::fs;

use serde_json::{Value, json};
use wiremock::matchers::{bearer_token, method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, ResponseTemplate};

use support::{Cli, TOKEN, mount_me, request_paths};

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
async fn show_masks_a_full_server_key_unless_show_secret() {
    let server = MockServer::start().await;
    let mut body = detail(3, 2, "gamma");
    body["data"]["connection"]["mothtrap"]["server_key"] = json!("mts_0123456789abcdef0123456789abcdef");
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

    let key = &masked.json()["data"]["connection"]["mothtrap"]["server_key"];
    assert_eq!(key, "mts_••••••••••••••••••••••••••••••••");
    assert!(!masked.stdout.contains("456789abcdef"), "{}", masked.stdout);
    let key = &shown.json()["data"]["connection"]["mothtrap"]["server_key"];
    assert_eq!(key, "mts_0123456789abcdef0123456789abcdef");
}

/// Server v0.8.0 and older send `dsn` and `rollbar` in the connection, with a
/// full Rollbar token for an owner. The CLI does not show them.
#[tokio::test]
async fn show_ignores_the_sentry_and_rollbar_fields_of_an_old_server() {
    let server = MockServer::start().await;
    let mut body = detail(3, 2, "gamma");
    body["data"]["connection"]["dsn"] = json!("https://public@errors.example.com/3");
    body["data"]["connection"]["rollbar"] = json!({
        "endpoint": "https://errors.example.com/api/1/",
        "item_url": "https://errors.example.com/api/1/item/",
        "access_token": "0123456789abcdef0123456789abcdef",
        "access_token_masked": false,
    });
    Mock::given(path("/api/v1/projects/3"))
        .respond_with(ok(&body))
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "3", "--show-secret"])
        .run()
        .await;

    let connection = &run.json()["data"]["connection"];
    assert!(connection.get("dsn").is_none(), "{connection}");
    assert!(connection.get("rollbar").is_none(), "{connection}");
    assert_eq!(connection["slug"], "gamma");
    assert!(!run.stdout.contains("456789abcdef"), "{}", run.stdout);
    assert!(!run.stdout.contains("public@"), "{}", run.stdout);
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

// ---- server-side slugs (server v0.8.0, slice S6) ----

/// The text of the 409 of a slug in two organizations of the user.
const AMBIGUOUS: &str =
    "The project slug `web` is in more than one of your organizations. Use one of: acme/web, beta/web.";

async fn mount_project_path(server: &MockServer, segment: &str, template: ResponseTemplate) {
    Mock::given(method("GET"))
        .and(path(format!("/api/v1/projects/{segment}")))
        .and(bearer_token(TOKEN))
        .respond_with(template)
        .mount(server)
        .await;
}

#[tokio::test]
async fn show_by_slug_on_a_v0_8_server_sends_the_slug_in_the_path() {
    let server = two_pages().await;
    mount_me(&server, "0.8.0", &[]).await;
    mount_project_path(&server, "gamma", ok(&detail(3, 2, "gamma"))).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "gamma"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(run.json()["data"]["project"]["id"], 3);
    let paths = request_paths(&server).await;
    assert_eq!(paths, ["/api/v1/me", "/api/v1/projects/gamma"], "no page scan");
}

#[tokio::test]
async fn show_org_slug_on_a_v0_8_server_encodes_the_slash() {
    let server = MockServer::start().await;
    mount_me(&server, "0.8.0", &[]).await;
    mount_project_path(&server, "acme%2Fweb", ok(&detail(5, 1, "web"))).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "acme/web"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(run.json()["data"]["project"]["id"], 5);
    assert_eq!(
        request_paths(&server).await,
        ["/api/v1/me", "/api/v1/projects/acme%2Fweb"]
    );
}

#[tokio::test]
async fn an_id_needs_no_version_check() {
    let server = MockServer::start().await;
    mount_me(&server, "0.8.0", &[]).await;
    mount_detail(&server, 3, 2, "gamma").await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "3"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(request_paths(&server).await, ["/api/v1/projects/3"]);
}

#[tokio::test]
async fn a_409_on_a_v0_8_server_exits_2_with_the_choices_of_the_server() {
    let server = MockServer::start().await;
    mount_me(&server, "0.8.0", &[]).await;
    mount_project_path(
        &server,
        "web",
        ResponseTemplate::new(409).set_body_json(json!({ "message": AMBIGUOUS })),
    )
    .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "web"])
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
    let errors = run.json()["errors"].as_array().expect("errors").clone();
    assert_eq!(errors.len(), 3, "{errors:?}");
    assert_eq!(errors[0]["code"], "ambiguous_project");
    assert_eq!(errors[1]["code"], "project_choice");
    assert_eq!(errors[2]["code"], "project_choice");
    let next: Vec<&str> = errors.iter().filter_map(|error| error["next"].as_str()).collect();
    assert_eq!(
        next,
        ["mothtrap projects show acme/web", "mothtrap projects show beta/web"]
    );
}

#[tokio::test]
async fn a_409_of_a_project_command_maps_to_the_choices_too() {
    let server = MockServer::start().await;
    mount_me(&server, "0.8.0", &[]).await;
    mount_project_path(
        &server,
        "web/issues",
        ResponseTemplate::new(409).set_body_json(json!({ "message": AMBIGUOUS })),
    )
    .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "list", "--project", "web"])
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
    let errors = run.json()["errors"].as_array().expect("errors").clone();
    assert_eq!(errors[0]["code"], "ambiguous_project");
    assert_eq!(errors[1]["next"], "mothtrap projects show acme/web");
}

#[tokio::test]
async fn a_project_command_on_a_v0_8_server_sends_the_encoded_org_slug() {
    let server = MockServer::start().await;
    mount_me(&server, "0.8.0", &[]).await;
    mount_project_path(&server, "acme%2Fweb/issues", ok(&page(&[], None))).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "list", "--project", "acme/web"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(
        request_paths(&server).await,
        ["/api/v1/me", "/api/v1/projects/acme%2Fweb/issues"]
    );
}

#[tokio::test]
async fn a_404_by_slug_on_a_v0_8_server_exits_21() {
    let server = MockServer::start().await;
    mount_me(&server, "0.8.0", &[]).await;
    mount_project_path(
        &server,
        "nope",
        ResponseTemplate::new(404).set_body_json(json!({"message": "Not Found."})),
    )
    .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "nope"])
        .run()
        .await;

    assert_eq!(run.code, Some(21), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "project_not_found");
    assert_eq!(error["next"], "mothtrap projects list");
    assert!(
        error["message"].as_str().is_some_and(|text| text.contains("nope")),
        "{error}"
    );
}

#[tokio::test]
async fn a_pre_release_of_v0_8_0_sends_the_slug_and_v0_7_scans_the_list() {
    for (version, server_side) in [
        ("0.8.0-beta.1", true),
        ("v0.8.1", true),
        ("0.7.9", false),
        ("0.7.0", false),
    ] {
        let server = two_pages().await;
        mount_me(&server, version, &[]).await;
        mount_project_path(&server, "gamma", ok(&detail(3, 2, "gamma"))).await;
        mount_detail(&server, 3, 2, "gamma").await;

        let run = Cli::new()
            .server(&server.uri())
            .args(["projects", "show", "gamma"])
            .run()
            .await;

        assert_eq!(run.code, Some(0), "{version}: {run:?}");
        let paths = request_paths(&server).await;
        let scanned = paths.iter().any(|path| path == "/api/v1/projects");
        assert_eq!(scanned, !server_side, "{version}: {paths:?}");
        assert_eq!(
            paths.iter().any(|path| path == "/api/v1/projects/gamma"),
            server_side,
            "{version}: {paths:?}"
        );
    }
}

/// Two `web` projects: id 5 in organization 1 (`acme`), id 9 in
/// organization 2 (`beta`).
async fn two_webs(version: &str) -> MockServer {
    let server = MockServer::start().await;
    mount_me(&server, version, &[(1, "acme"), (2, "beta")]).await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects"))
        .respond_with(ok(&page(&[project(5, 1, "web"), project(9, 2, "web")], None)))
        .mount(&server)
        .await;
    mount_detail(&server, 5, 1, "web").await;
    mount_detail(&server, 9, 2, "web").await;
    server
}

#[tokio::test]
async fn org_slug_on_a_v0_7_server_finds_the_project_of_that_organization() {
    let server = two_webs("0.7.0").await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "BETA/web"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(run.json()["data"]["project"]["id"], 9);
    assert!(
        !request_paths(&server).await.iter().any(|path| path.contains("%2F")),
        "an old server gets the id"
    );
}

#[tokio::test]
async fn org_slug_on_a_v0_7_server_with_no_match_exits_21() {
    let server = two_webs("0.7.0").await;

    for wanted in ["gamma/web", "acme/shop"] {
        let run = Cli::new()
            .server(&server.uri())
            .args(["projects", "show", wanted])
            .run()
            .await;

        assert_eq!(run.code, Some(21), "{wanted}: {run:?}");
        let error = &run.json()["errors"][0];
        assert_eq!(error["code"], "project_not_found", "{wanted}");
        assert!(
            error["message"].as_str().is_some_and(|text| text.contains(wanted)),
            "{error}"
        );
    }
}

#[tokio::test]
async fn a_slug_on_a_v0_7_server_in_two_organizations_names_the_org_slug_choices() {
    let server = two_webs("0.7.0").await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "web"])
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
    let errors = run.json()["errors"].as_array().expect("errors").clone();
    assert_eq!(errors[0]["code"], "ambiguous_project");
    let next: Vec<&str> = errors.iter().filter_map(|error| error["next"].as_str()).collect();
    assert_eq!(next, ["mothtrap projects show 5", "mothtrap projects show 9"]);
}

#[tokio::test]
async fn org_slug_on_a_server_with_no_me_route_exits_33() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects"))
        .respond_with(ok(&page(&[project(5, 1, "web")], None)))
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["projects", "show", "acme/web"])
        .run()
        .await;

    assert_eq!(run.code, Some(33), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "server_too_old");
}

#[tokio::test]
async fn a_bad_org_slug_is_a_usage_error_before_any_request() {
    let server = MockServer::start().await;

    for wanted in ["acme/", "/web", "acme/web/x"] {
        let run = Cli::new()
            .server(&server.uri())
            .args(["projects", "show", wanted])
            .run()
            .await;

        assert_eq!(run.code, Some(2), "{wanted}: {run:?}");
        assert_eq!(run.json()["errors"][0]["code"], "invalid_project", "{wanted}");
    }
    assert_eq!(request_paths(&server).await, Vec::<String>::new());
}
