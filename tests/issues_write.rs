//! The write commands of `mothtrap issues` against a fake Mothtrap server:
//! `resolve`, `unresolve`, `mute`, `assign`, `comment` and `comments`.

mod support;

use serde_json::{Value, json};
use wiremock::matchers::{bearer_token, method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use support::{Cli, TOKEN, mount_me, request_paths};

/// One issue in the shape of `issue_detail::issue_fields` of the server. The
/// `PATCH /issues/{issue}` answer has these fields under `data`.
fn issue(id: u64, changes: &Value) -> Value {
    let mut issue = json!({
        "id": id,
        "short_id": format!("MOTH-{id}"),
        "project_id": 3,
        "title": "RuntimeException: Card declined",
        "culprit": "App\\Http\\Controllers\\CheckoutController::store",
        "level": "error",
        "platform": "php",
        "status": "unresolved",
        "is_regression": false,
        "regressed_at": null,
        "resolved_at": null,
        "resolved_in_release": null,
        "resolved_in_next_release": false,
        "muted_until": null,
        "first_seen": "2026-12-18T09:00:00Z",
        "first_release": "shop@2.4.0",
        "last_release": "shop@2.4.1",
        "assignee": null,
        "last_seen": "2026-12-19T08:30:00Z",
        "times_seen": 7,
        "users_seen": 2,
    });
    if let (Some(issue), Some(changes)) = (issue.as_object_mut(), changes.as_object()) {
        for (key, value) in changes {
            issue.insert(key.clone(), value.clone());
        }
    }
    issue
}

fn ok(body: &Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

/// Answers `PATCH /issues/{id}` with the issue and `changes`.
async fn mount_patch(server: &MockServer, id: u64, changes: &Value) {
    Mock::given(method("PATCH"))
        .and(path(format!("/api/v1/issues/{id}")))
        .and(bearer_token(TOKEN))
        .respond_with(ok(&json!({"data": issue(id, changes)})))
        .mount(server)
        .await;
}

async fn mount_patch_status(server: &MockServer, id: u64, status: u16, body: &Value) {
    Mock::given(method("PATCH"))
        .and(path(format!("/api/v1/issues/{id}")))
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
        .mount(server)
        .await;
}

/// The JSON bodies of the requests with `verb` to `wanted`, in order.
fn bodies(requests: &[Request], verb: &str, wanted: &str) -> Vec<Value> {
    requests
        .iter()
        .filter(|request| request.method.as_str() == verb && request.url.path() == wanted)
        .map(|request| serde_json::from_slice(&request.body).expect("a JSON body"))
        .collect()
}

async fn requests(server: &MockServer) -> Vec<Request> {
    server.received_requests().await.expect("the requests")
}

// ---- resolve, unresolve, mute ----

#[tokio::test]
async fn resolve_sends_the_status_and_gives_the_resolve_fields() {
    let server = MockServer::start().await;
    mount_patch(
        &server,
        12,
        &json!({"status": "resolved", "resolved_at": "2026-12-19T10:00:00Z"}),
    )
    .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "resolve", "MOTH-12"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], true);
    assert_eq!(envelope["command"], "client.issues.resolve");
    assert_eq!(
        envelope["data"],
        json!({"items": [{
            "id": 12,
            "short_id": "MOTH-12",
            "ok": true,
            "status": "resolved",
            "resolved_in_release": null,
            "resolved_in_next_release": false,
        }]})
    );
    assert_eq!(
        bodies(&requests(&server).await, "PATCH", "/api/v1/issues/12"),
        [json!({"status": "resolved"})]
    );
}

#[tokio::test]
async fn resolve_in_a_release_or_in_the_next_release() {
    let server = MockServer::start().await;
    mount_patch(
        &server,
        12,
        &json!({"status": "resolved", "resolved_in_release": "shop@2.4.1"}),
    )
    .await;

    let in_release = Cli::new()
        .server(&server.uri())
        .args(["issues", "resolve", "12", "--in-release", "shop@2.4.1"])
        .run()
        .await;
    let next = Cli::new()
        .server(&server.uri())
        .args(["issues", "resolve", "12", "--next-release"])
        .run()
        .await;
    let both = Cli::new()
        .server(&server.uri())
        .args(["issues", "resolve", "12", "--next-release", "--in-release", "x"])
        .run()
        .await;

    assert_eq!(in_release.code, Some(0), "{in_release:?}");
    assert_eq!(
        in_release.json()["data"]["items"][0]["resolved_in_release"],
        "shop@2.4.1"
    );
    assert_eq!(next.code, Some(0), "{next:?}");
    assert_eq!(both.code, Some(2), "{both:?}");
    assert_eq!(
        bodies(&requests(&server).await, "PATCH", "/api/v1/issues/12"),
        [
            json!({"status": "resolved", "in_release": "shop@2.4.1"}),
            json!({"status": "resolved", "in_next_release": true}),
        ]
    );
}

#[tokio::test]
async fn unresolve_sends_the_status() {
    let server = MockServer::start().await;
    mount_patch(&server, 12, &json!({"status": "unresolved"})).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "unresolve", "12"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(run.json()["command"], "client.issues.unresolve");
    assert_eq!(
        run.json()["data"],
        json!({"items": [{"id": 12, "short_id": "MOTH-12", "ok": true, "status": "unresolved"}]})
    );
    assert_eq!(
        bodies(&requests(&server).await, "PATCH", "/api/v1/issues/12"),
        [json!({"status": "unresolved"})]
    );
}

#[tokio::test]
async fn mute_with_no_end_until_a_time_or_for_a_duration() {
    let server = MockServer::start().await;
    mount_patch(
        &server,
        12,
        &json!({"status": "muted", "muted_until": "2026-12-31T00:00:00Z"}),
    )
    .await;

    for args in [
        vec!["issues", "mute", "12"],
        vec!["issues", "mute", "12", "--until", "2026-12-31T00:00:00Z"],
        vec!["issues", "mute", "12", "--for", "24h"],
    ] {
        let run = Cli::new().server(&server.uri()).args(args.clone()).run().await;

        assert_eq!(run.code, Some(0), "{args:?}: {run:?}");
        assert_eq!(run.json()["command"], "client.issues.mute");
        assert_eq!(
            run.json()["data"]["items"][0],
            json!({"id": 12, "short_id": "MOTH-12", "ok": true, "status": "muted", "muted_until": "2026-12-31T00:00:00Z"}),
            "{args:?}"
        );
    }

    let sent = bodies(&requests(&server).await, "PATCH", "/api/v1/issues/12");
    assert_eq!(sent[0], json!({"status": "muted"}));
    assert_eq!(
        sent[1],
        json!({"status": "muted", "muted_until": "2026-12-31T00:00:00Z"})
    );
    assert_eq!(sent[2]["status"], "muted");
    let until = sent[2]["muted_until"].as_str().expect("a time");
    assert!(
        until.len() == 20 && until.ends_with('Z') && until.as_bytes()[10] == b'T',
        "an RFC 3339 time in UTC: {until}"
    );
}

#[tokio::test]
async fn mute_refuses_a_bad_duration_and_two_end_flags() {
    for args in [
        vec!["issues", "mute", "12", "--for", "soon"],
        vec!["issues", "mute", "12", "--for", "0h"],
        vec!["issues", "mute", "12", "--for", "24h", "--until", "2026-12-31"],
    ] {
        let run = Cli::new()
            .env("MOTHTRAP_URL", "http://127.0.0.1:9")
            .env("MOTHTRAP_TOKEN", TOKEN)
            .args(args.clone())
            .run()
            .await;

        assert_eq!(run.code, Some(2), "{args:?}: {run:?}");
    }
}

#[tokio::test]
async fn an_action_that_changes_nothing_exits_0() {
    // The issue is already resolved. The server answers 200 with the same
    // state and does not say that nothing changed.
    let server = MockServer::start().await;
    mount_patch(
        &server,
        12,
        &json!({"status": "resolved", "resolved_at": "2026-12-01T10:00:00Z"}),
    )
    .await;

    let first = Cli::new()
        .server(&server.uri())
        .args(["issues", "resolve", "12"])
        .run()
        .await;
    let second = Cli::new()
        .server(&server.uri())
        .args(["issues", "resolve", "12"])
        .run()
        .await;

    for run in [first, second] {
        assert_eq!(run.code, Some(0), "{run:?}");
        assert_eq!(run.json()["ok"], true);
        assert_eq!(run.json()["data"]["items"][0]["status"], "resolved");
    }
}

#[tokio::test]
async fn a_bad_id_stops_the_command_before_any_request() {
    let server = MockServer::start().await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "resolve", "12", "12abc"])
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "invalid_issue_id");
    assert!(requests(&server).await.is_empty());
}

// ---- batches ----

#[tokio::test]
async fn many_ids_run_one_by_one_and_a_partial_failure_keeps_each_result() {
    let server = MockServer::start().await;
    mount_patch(&server, 12, &json!({"status": "resolved"})).await;
    mount_patch_status(&server, 98, 404, &json!({"message": "Not Found."})).await;
    mount_patch_status(
        &server,
        13,
        422,
        &json!({
            "message": "The issue has no release. Resolve it with no release.",
            "errors": {"in_next_release": ["The issue has no release. Resolve it with no release."]},
        }),
    )
    .await;
    mount_patch(&server, 14, &json!({"status": "resolved"})).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "resolve", "12", "MOTH-98", "13", "14", "--next-release"])
        .run()
        .await;

    assert_eq!(run.code, Some(21), "the code of the first error: {run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], false);
    let items = envelope["data"]["items"].as_array().expect("items");
    let summary: Vec<(u64, bool)> = items
        .iter()
        .map(|item| (item["id"].as_u64().expect("an id"), item["ok"] == true))
        .collect();
    assert_eq!(summary, [(12, true), (98, false), (13, false), (14, true)]);
    assert_eq!(items[1], json!({"id": 98, "ok": false, "error": "issue_not_found"}));
    assert_eq!(items[2], json!({"id": 13, "ok": false, "error": "validation_failed"}));
    let errors = envelope["errors"].as_array().expect("errors");
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert_eq!(errors[0]["code"], "issue_not_found");
    assert!(
        errors[0]["message"]
            .as_str()
            .is_some_and(|text| text.contains("MOTH-98"))
    );
    assert_eq!(errors[1]["code"], "validation_failed");
    assert!(
        errors[1]["message"]
            .as_str()
            .is_some_and(|text| text.starts_with("13: in_next_release:")),
        "{errors:?}"
    );
    let sent = requests(&server).await;
    let paths: Vec<&str> = sent.iter().map(|request| request.url.path()).collect();
    assert_eq!(
        paths,
        [
            "/api/v1/me",
            "/api/v1/issues/12",
            "/api/v1/issues/98",
            "/api/v1/issues/13",
            "/api/v1/issues/14"
        ],
        "one version check for the short id, then one request for each id, in order"
    );
}

#[tokio::test]
async fn an_error_for_every_id_stops_the_batch_and_marks_the_ids_not_sent() {
    let server = MockServer::start().await;
    mount_patch(&server, 12, &json!({"status": "unresolved"})).await;
    mount_patch_status(&server, 13, 401, &json!({"message": "Unauthenticated."})).await;
    mount_patch(&server, 14, &json!({"status": "unresolved"})).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "unresolve", "12", "13", "14"])
        .run()
        .await;

    assert_eq!(run.code, Some(11), "{run:?}");
    let envelope = run.json();
    assert_eq!(
        envelope["data"]["items"],
        json!([
            {"id": 12, "short_id": "MOTH-12", "ok": true, "status": "unresolved"},
            {"id": 13, "ok": false, "error": "token_rejected"},
            {"id": 14, "ok": false, "error": "not_sent"},
        ])
    );
    assert_eq!(envelope["errors"].as_array().map(Vec::len), Some(1));
    assert_eq!(requests(&server).await.len(), 2, "no request after the 401");
}

#[tokio::test]
async fn a_missing_ability_exits_12_and_names_the_ability() {
    let server = MockServer::start().await;
    let body = json!({"message": "This token does not have the issues:write ability."});
    Mock::given(method("PATCH"))
        .respond_with(ResponseTemplate::new(403).set_body_json(&body))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(403).set_body_json(&body))
        .mount(&server)
        .await;

    for args in [
        vec!["issues", "resolve", "12", "13"],
        vec!["issues", "unresolve", "12"],
        vec!["issues", "mute", "12"],
        vec!["issues", "assign", "12", "--to", "4"],
        vec!["issues", "comment", "12", "--body", "Fixed."],
    ] {
        let run = Cli::new().server(&server.uri()).args(args.clone()).run().await;

        assert_eq!(run.code, Some(12), "{args:?}: {run:?}");
        let error = &run.json()["errors"][0];
        assert_eq!(error["code"], "missing_ability", "{args:?}");
        assert!(
            error["fix"].as_str().is_some_and(|fix| fix.contains("issues:write")),
            "{args:?}: {error}"
        );
    }
}

#[tokio::test]
async fn a_role_that_is_too_low_exits_13() {
    let server = MockServer::start().await;
    let body = json!({"message": "This action is unauthorized."});
    Mock::given(method("PATCH"))
        .respond_with(ResponseTemplate::new(403).set_body_json(&body))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(403).set_body_json(&body))
        .mount(&server)
        .await;

    for args in [
        vec!["issues", "resolve", "12"],
        vec!["issues", "comment", "12", "--body", "Fixed."],
    ] {
        let run = Cli::new().server(&server.uri()).args(args.clone()).run().await;

        assert_eq!(run.code, Some(13), "{args:?}: {run:?}");
        assert_eq!(run.json()["errors"][0]["code"], "role_too_low", "{args:?}");
    }
}

// ---- assign ----

#[tokio::test]
async fn assign_to_a_user_id_or_to_none() {
    let server = MockServer::start().await;
    mount_patch(&server, 12, &json!({"assignee": {"id": 4, "name": "Ana"}})).await;
    mount_patch(&server, 13, &json!({"assignee": null})).await;

    let to_user = Cli::new()
        .server(&server.uri())
        .args(["issues", "assign", "12", "--to", "4"])
        .run()
        .await;
    let to_none = Cli::new()
        .server(&server.uri())
        .args(["issues", "assign", "13", "--to", "none"])
        .run()
        .await;

    assert_eq!(to_user.code, Some(0), "{to_user:?}");
    assert_eq!(to_user.json()["command"], "client.issues.assign");
    assert_eq!(
        to_user.json()["data"],
        json!({"items": [{"id": 12, "short_id": "MOTH-12", "ok": true, "assignee": {"id": 4, "name": "Ana"}}]})
    );
    assert_eq!(to_none.code, Some(0), "{to_none:?}");
    assert_eq!(to_none.json()["data"]["items"][0]["assignee"], Value::Null);
    let sent = requests(&server).await;
    assert_eq!(bodies(&sent, "PATCH", "/api/v1/issues/12"), [json!({"assignee_id": 4})]);
    assert_eq!(
        bodies(&sent, "PATCH", "/api/v1/issues/13"),
        [json!({"assignee_id": null})]
    );
}

#[tokio::test]
async fn assign_to_me_reads_the_user_of_the_token() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/me"))
        .and(bearer_token(TOKEN))
        .respond_with(ok(&json!({"data": {
            "user": {"id": 7, "name": "QA", "email": "qa@example.com"},
            "organizations": [],
            "token": {"id": 1, "name": "agent", "abilities": ["issues:write"], "expires_at": null, "last_used_at": null},
            "server": {"version": "0.7.0", "protocol": "1.2"},
        }})))
        .expect(1)
        .mount(&server)
        .await;
    mount_patch(&server, 12, &json!({"assignee": {"id": 7, "name": "QA"}})).await;
    mount_patch(&server, 13, &json!({"assignee": {"id": 7, "name": "QA"}})).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "assign", "12", "MOTH-13", "--to", "me"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let sent = requests(&server).await;
    assert_eq!(bodies(&sent, "PATCH", "/api/v1/issues/12"), [json!({"assignee_id": 7})]);
    assert_eq!(bodies(&sent, "PATCH", "/api/v1/issues/13"), [json!({"assignee_id": 7})]);
}

#[tokio::test]
async fn assign_to_me_on_a_server_with_no_me_route_exits_33() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/me"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "assign", "12", "--to", "me"])
        .run()
        .await;

    assert_eq!(run.code, Some(33), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "server_too_old");
    assert!(
        error["message"].as_str().is_some_and(|text| text.contains("v0.7.0")),
        "{error}"
    );
    assert!(
        bodies(&requests(&server).await, "PATCH", "/api/v1/issues/12").is_empty(),
        "no change without the user id"
    );
}

#[tokio::test]
async fn assign_by_a_name_exits_2() {
    let server = MockServer::start().await;

    let name = Cli::new()
        .server(&server.uri())
        .args(["issues", "assign", "12", "--to", "ana"])
        .run()
        .await;

    assert_eq!(name.code, Some(2), "{name:?}");
    assert_eq!(name.json()["errors"][0]["code"], "invalid_assignee");
    assert!(requests(&server).await.is_empty());
}

#[tokio::test]
async fn assign_by_email_on_a_v0_8_server_sends_assignee_email() {
    let server = MockServer::start().await;
    mount_me(&server, "0.8.0", &[]).await;
    mount_patch(&server, 12, &json!({"assignee": {"id": 4, "name": "Ana"}})).await;
    Mock::given(method("PATCH"))
        .and(path("/api/v1/issues/MOTH-13"))
        .and(bearer_token(TOKEN))
        .respond_with(ok(
            &json!({"data": issue(13, &json!({"assignee": {"id": 4, "name": "Ana"}}))}),
        ))
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "assign", "12", "MOTH-13", "--to", "Ana@Example.com"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(
        run.json()["data"]["items"][1],
        json!({"id": 13, "short_id": "MOTH-13", "ok": true, "assignee": {"id": 4, "name": "Ana"}})
    );
    let sent = requests(&server).await;
    assert_eq!(
        bodies(&sent, "PATCH", "/api/v1/issues/12"),
        [json!({"assignee_email": "Ana@Example.com"})]
    );
    assert_eq!(
        bodies(&sent, "PATCH", "/api/v1/issues/MOTH-13"),
        [json!({"assignee_email": "Ana@Example.com"})]
    );
    let me_calls = request_paths(&server)
        .await
        .iter()
        .filter(|path| *path == "/api/v1/me")
        .count();
    assert_eq!(me_calls, 1, "one version check for the batch");
}

#[tokio::test]
async fn assign_to_a_non_member_email_exits_20_with_the_field() {
    let server = MockServer::start().await;
    mount_me(&server, "0.8.0", &[]).await;
    mount_patch_status(
        &server,
        12,
        422,
        &json!({
            "message": "The assignee must be a member of the organization of the project.",
            "errors": {"assignee_email": ["The assignee must be a member of the organization of the project."]},
        }),
    )
    .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "assign", "12", "--to", "far@example.com"])
        .run()
        .await;

    assert_eq!(run.code, Some(20), "{run:?}");
    let envelope = run.json();
    assert_eq!(
        envelope["data"]["items"][0],
        json!({"id": 12, "ok": false, "error": "validation_failed"})
    );
    let error = &envelope["errors"][0];
    assert_eq!(error["code"], "validation_failed");
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|text| text.contains("assignee_email (--to)") && text.contains("must be a member")),
        "{error}"
    );
}

#[tokio::test]
async fn assign_by_email_on_an_older_server_exits_33_with_the_minimum_version() {
    for version in [Some("0.7.0"), Some("0.7.9-beta.1"), None] {
        let server = MockServer::start().await;
        match version {
            Some(version) => mount_me(&server, version, &[]).await,
            None => {
                Mock::given(method("GET"))
                    .and(path("/api/v1/me"))
                    .respond_with(ResponseTemplate::new(404))
                    .mount(&server)
                    .await;
            }
        }

        let run = Cli::new()
            .server(&server.uri())
            .args(["issues", "assign", "12", "--to", "ana@example.com"])
            .run()
            .await;

        assert_eq!(run.code, Some(33), "{version:?}: {run:?}");
        let error = &run.json()["errors"][0];
        assert_eq!(error["code"], "server_too_old", "{version:?}");
        assert!(
            error["message"].as_str().is_some_and(|text| text.contains("v0.8.0")),
            "{error}"
        );
        assert!(
            error["fix"]
                .as_str()
                .is_some_and(|text| text.contains("--to <USER_ID>")),
            "{error}"
        );
        assert!(
            bodies(&requests(&server).await, "PATCH", "/api/v1/issues/12").is_empty(),
            "{version:?}: no change"
        );
    }
}

#[tokio::test]
async fn a_write_on_a_v0_8_server_sends_the_short_id_and_an_older_server_gets_the_number() {
    for (version, wanted) in [("0.8.0", "/api/v1/issues/MOTH-12"), ("0.7.0", "/api/v1/issues/12")] {
        let server = MockServer::start().await;
        mount_me(&server, version, &[]).await;
        for segment in ["MOTH-12", "12"] {
            Mock::given(method("PATCH"))
                .and(path(format!("/api/v1/issues/{segment}")))
                .respond_with(ok(&json!({"data": issue(12, &json!({"status": "resolved"}))})))
                .mount(&server)
                .await;
        }

        let run = Cli::new()
            .server(&server.uri())
            .args(["issues", "resolve", "MOTH-12"])
            .run()
            .await;

        assert_eq!(run.code, Some(0), "{version}: {run:?}");
        assert_eq!(request_paths(&server).await, ["/api/v1/me", wanted], "{version}");
    }
}

// ---- comment, comments ----

fn comment(id: u64, body: &str) -> Value {
    json!({"id": id, "body": body, "user": {"id": 7, "name": "QA"}, "created_at": "2026-12-19T10:00:00Z"})
}

async fn mount_comment_post(server: &MockServer, id: u64) {
    Mock::given(method("POST"))
        .and(path(format!("/api/v1/issues/{id}/comments")))
        .and(bearer_token(TOKEN))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({"data": comment(31, "Fixed in abc123.")})))
        .mount(server)
        .await;
}

#[tokio::test]
async fn comment_sends_the_body_of_the_flag() {
    let server = MockServer::start().await;
    mount_comment_post(&server, 12).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "comment", "MOTH-12", "--body", "Fixed in abc123."])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["command"], "client.issues.comment");
    assert_eq!(envelope["data"], json!({"comment": comment(31, "Fixed in abc123.")}));
    assert_eq!(
        bodies(&requests(&server).await, "POST", "/api/v1/issues/12/comments"),
        [json!({"body": "Fixed in abc123."})]
    );
}

#[tokio::test]
async fn comment_reads_the_body_from_stdin() {
    let server = MockServer::start().await;
    mount_comment_post(&server, 12).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "comment", "12", "--body", "-"])
        .stdin("The cause was a null card.\nFixed in abc123.\n")
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(
        bodies(&requests(&server).await, "POST", "/api/v1/issues/12/comments"),
        [json!({"body": "The cause was a null card.\nFixed in abc123."})]
    );
}

#[tokio::test]
async fn comment_refuses_an_empty_body() {
    let server = MockServer::start().await;

    let flag = Cli::new()
        .server(&server.uri())
        .args(["issues", "comment", "12", "--body", "  "])
        .run()
        .await;
    let stdin = Cli::new()
        .server(&server.uri())
        .args(["issues", "comment", "12", "--body", "-"])
        .stdin("\n")
        .run()
        .await;

    for run in [flag, stdin] {
        assert_eq!(run.code, Some(2), "{run:?}");
        assert_eq!(run.json()["errors"][0]["code"], "empty_comment");
    }
    assert!(requests(&server).await.is_empty());
}

#[tokio::test]
async fn comment_on_a_missing_issue_exits_21() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "comment", "MOTH-99", "--body", "x"])
        .run()
        .await;

    assert_eq!(run.code, Some(21), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "issue_not_found");
}

#[tokio::test]
async fn comments_lists_the_comments_of_a_server_with_no_pages() {
    // Server v0.6.0 gives all the comments in one answer with no meta.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/issues/12/comments"))
        .and(bearer_token(TOKEN))
        .respond_with(ok(&json!({"data": [comment(1, "First."), comment(2, "Second.")]})))
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "comments", "MOTH-12"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["command"], "client.issues.comments");
    assert_eq!(
        envelope["data"],
        json!({"items": [comment(1, "First."), comment(2, "Second.")]})
    );
}

#[tokio::test]
async fn comments_follows_the_pages_when_the_server_sends_a_cursor() {
    let server = MockServer::start().await;
    let meta = |next: Option<&str>| json!({"per_page": 1, "total": null, "next_cursor": next, "prev_cursor": null});
    Mock::given(method("GET"))
        .and(path("/api/v1/issues/12/comments"))
        .and(query_param_is_missing("cursor"))
        .respond_with(ok(&json!({"data": [comment(1, "First.")], "meta": meta(Some("c2"))})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/issues/12/comments"))
        .and(query_param("cursor", "c2"))
        .respond_with(ok(&json!({"data": [comment(2, "Second.")], "meta": meta(None)})))
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "comments", "12", "--fields", "id,body"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(
        run.json()["data"],
        json!({"items": [{"id": 1, "body": "First."}, {"id": 2, "body": "Second."}]})
    );
    assert_eq!(requests(&server).await.len(), 2);
}

#[tokio::test]
async fn comments_of_a_missing_issue_exits_21() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "comments", "99"])
        .run()
        .await;

    assert_eq!(run.code, Some(21), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "issue_not_found");
}

#[tokio::test]
async fn a_partial_resolve_matches_the_snapshot() {
    let server = MockServer::start().await;
    mount_patch(
        &server,
        12,
        &json!({"status": "resolved", "resolved_in_release": "shop@2.4.1"}),
    )
    .await;
    mount_patch_status(&server, 99, 404, &json!({"message": "Not Found."})).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "resolve", "MOTH-12", "MOTH-99", "--in-release", "shop@2.4.1"])
        .run()
        .await;

    insta::assert_snapshot!(serde_json::to_string_pretty(&run.json()).expect("JSON"));
}
