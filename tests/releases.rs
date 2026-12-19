//! `mothtrap releases list` against a fake Mothtrap server.

mod support;

use serde_json::{Value, json};
use wiremock::matchers::{bearer_token, method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use support::{Cli, TOKEN};

/// One release, in the shape of `ReleaseRow` of the server.
fn release(id: u64, version: &str) -> Value {
    json!({
        "id": id,
        "version": version,
        "created_at": "2026-12-18T09:00:00Z",
        "first_event": "2026-12-18T09:01:00Z",
        "last_event": "2026-12-19T08:30:00Z",
        "events": 17,
        "new_issues": 2,
        "last_deploy": {"environment": "production", "deployed_at": "2026-12-18T09:05:00Z"},
    })
}

fn page(items: &[Value], next_cursor: Option<&str>) -> Value {
    json!({
        "data": items,
        "meta": {"per_page": 25, "total": null, "next_cursor": next_cursor, "prev_cursor": null, "from": null, "to": null},
    })
}

fn ok(body: &Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

async fn requests(server: &MockServer) -> Vec<Request> {
    server.received_requests().await.expect("the requests")
}

fn query(request: &Request) -> Vec<(String, String)> {
    request
        .url
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect()
}

#[tokio::test]
async fn list_maps_limit_and_cursor_to_the_server_params() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects/3/releases"))
        .and(bearer_token(TOKEN))
        .respond_with(ok(&page(&[release(8, "shop@2.4.1")], Some("c3"))))
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args([
            "releases",
            "list",
            "--project",
            "3",
            "--limit",
            "5",
            "--cursor",
            "c2",
            "--json",
        ])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["command"], "client.releases.list");
    assert_eq!(envelope["data"]["items"][0]["version"], "shop@2.4.1");
    assert_eq!(envelope["data"]["next_cursor"], "c3");
    let sent = requests(&server).await;
    assert_eq!(
        query(&sent[0]),
        [
            ("per_page".to_owned(), "5".to_owned()),
            ("cursor".to_owned(), "c2".to_owned())
        ]
    );
}

#[tokio::test]
async fn list_sends_no_param_by_default_and_all_follows_each_page() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects/3/releases"))
        .and(query_param("cursor", "c2"))
        .respond_with(ok(&page(&[release(7, "shop@2.4.0")], None)))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects/3/releases"))
        .and(query_param_is_missing("cursor"))
        .respond_with(ok(&page(&[release(8, "shop@2.4.1")], Some("c2"))))
        .mount(&server)
        .await;

    let one = Cli::new()
        .server(&server.uri())
        .env("MOTHTRAP_PROJECT", "3")
        .args(["releases", "list", "--json"])
        .run()
        .await;
    let all = Cli::new()
        .server(&server.uri())
        .env("MOTHTRAP_PROJECT", "3")
        .args(["releases", "list", "--all", "--json"])
        .run()
        .await;

    assert_eq!(one.code, Some(0), "{one:?}");
    assert_eq!(one.json()["data"]["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(requests(&server).await[0].url.query(), None);
    let data = &all.json()["data"];
    let versions: Vec<&str> = data["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter_map(|item| item["version"].as_str())
        .collect();
    assert_eq!(versions, ["shop@2.4.1", "shop@2.4.0"]);
    assert_eq!(data["next_cursor"], Value::Null);
}

#[tokio::test]
async fn list_refuses_a_bad_limit_with_exit_2() {
    let server = MockServer::start().await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["releases", "list", "--project", "3", "--limit", "500", "--json"])
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
    assert!(requests(&server).await.is_empty());
}

#[tokio::test]
async fn list_fields_select_the_fields_of_each_release() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects/3/releases"))
        .respond_with(ok(&page(&[release(8, "shop@2.4.1")], None)))
        .mount(&server)
        .await;

    let fields = Cli::new()
        .server(&server.uri())
        .args(["releases", "list", "--project", "3", "--fields", "id,version", "--json"])
        .run()
        .await;

    assert_eq!(fields.code, Some(0), "{fields:?}");
    assert_eq!(
        fields.json()["data"]["items"][0],
        json!({"id": 8, "version": "shop@2.4.1"})
    );
}

#[tokio::test]
async fn list_with_no_project_exits_22_and_a_missing_project_exits_21() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects/9/releases"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({"message": "Not Found."})))
        .mount(&server)
        .await;

    let none = Cli::new()
        .server(&server.uri())
        .args(["releases", "list", "--json"])
        .run()
        .await;
    let missing = Cli::new()
        .server(&server.uri())
        .args(["releases", "list", "--project", "9", "--json"])
        .run()
        .await;

    assert_eq!(none.code, Some(22), "{none:?}");
    assert_eq!(missing.code, Some(21), "{missing:?}");
    assert_eq!(missing.json()["errors"][0]["code"], "project_not_found");
}

#[tokio::test]
async fn list_with_a_token_that_lacks_the_ability_exits_12() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects/3/releases"))
        .respond_with(
            ResponseTemplate::new(403)
                .set_body_json(json!({"message": "This token does not have the releases:read ability."})),
        )
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["releases", "list", "--project", "3", "--json"])
        .run()
        .await;

    assert_eq!(run.code, Some(12), "{run:?}");
}
