//! The errors that each command can give: a server that is down, a URL that
//! is not a Mothtrap instance, a rejected token, and a field with no record.

mod support;

use serde_json::{Value, json};
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, ResponseTemplate};

use support::Cli;

const DEPLOY: &[&str] = &["deploys", "new", "--release", "a", "--env", "b", "--project", "3"];

/// A server that answers each request with the same status and body.
async fn server(answer: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(any()).respond_with(answer).mount(&server).await;
    server
}

/// The page of another web app, for example the login page of a proxy.
fn html() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw("<!doctype html><html>Log in</html>", "text/html")
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

#[tokio::test]
async fn a_deploy_is_not_recorded_when_the_answer_has_no_deploy() {
    let server = server(html()).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(DEPLOY.iter().copied())
        .run()
        .await;

    assert_eq!(run.code, Some(1), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], false);
    assert_eq!(envelope["data"]["deploy"], Value::Null);
    assert!(!text(&envelope["data"]["client_id"]).is_empty(), "{envelope}");
    assert!(text(&envelope["errors"][0]["fix"]).contains("--url"), "{envelope}");
}

#[tokio::test]
async fn a_list_from_a_url_that_is_not_mothtrap_tells_to_check_the_url() {
    let server = server(html()).await;

    for args in [
        &["issues", "list", "--project", "3"][..],
        &["releases", "list", "--project", "3"],
        &["issues", "comments", "1"],
        &["projects", "list"],
    ] {
        let run = Cli::new().server(&server.uri()).args(args.iter().copied()).run().await;

        assert_eq!(run.code, Some(1), "{run:?}");
        let error = &run.json()["errors"][0];
        assert_eq!(error["code"], "not_a_list");
        assert!(text(&error["fix"]).contains("--url"), "{error}");
        assert!(!text(&error["fix"]).contains("--paginate"), "{error}");
    }
}

#[tokio::test]
async fn the_api_command_still_explains_paginate() {
    let server = server(ResponseTemplate::new(200).set_body_json(json!({"data": {}}))).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["api", "GET", "/me", "--paginate"])
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
    assert!(text(&run.json()["errors"][0]["fix"]).contains("--paginate"), "{run:?}");
}

#[test]
fn a_server_that_is_down_gives_one_short_cause_and_the_next_command() {
    let run = Cli::new()
        .server("http://127.0.0.1:9")
        .args(["issues", "list", "--project", "3"])
        .run_blocking();

    assert_eq!(run.code, Some(31), "{run:?}");
    let error = &run.json()["errors"][0];
    let message = text(&error["message"]);
    assert!(message.starts_with("Cannot reach http://127.0.0.1:9: "), "{message}");
    assert_eq!(message.matches("127.0.0.1").count(), 1, "{message}");
    assert!(!message.contains("client error"), "{message}");
    assert!(text(&error["fix"]).contains("instance runs"), "{error}");
    assert_eq!(error["next"], "mothtrap doctor");
}

#[tokio::test]
async fn a_rejected_token_names_the_token_page_and_the_command_that_shows_the_source() {
    let server = server(ResponseTemplate::new(401).set_body_json(json!({"message": "Unauthenticated."}))).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["issues", "list", "--project", "3"])
        .run()
        .await;

    assert_eq!(run.code, Some(11), "{run:?}");
    let error = &run.json()["errors"][0];
    assert!(text(&error["fix"]).contains("/settings/tokens"), "{error}");
    assert_eq!(error["next"], "mothtrap auth status");
}

#[tokio::test]
async fn a_field_that_no_record_has_gives_a_warning_with_the_fields() {
    let page = json!({"data": [{"id": 1, "slug": "shop"}], "meta": {"next_cursor": null}});
    let empty = json!({"data": [], "meta": {"next_cursor": null}});
    let full = server(ResponseTemplate::new(200).set_body_json(page)).await;
    let none = server(ResponseTemplate::new(200).set_body_json(empty)).await;
    let list = |server: &MockServer, fields: &str| {
        Cli::new()
            .server(&server.uri())
            .args(["projects", "list", "--fields", fields])
            .run()
    };

    let wrong = list(&full, "id,nope").await;
    let right = list(&full, "id,slug").await;
    let no_record = list(&none, "nope").await;

    assert_eq!(wrong.code, Some(0), "{wrong:?}");
    assert!(
        wrong
            .stderr
            .contains("No record has the field nope. The fields are: id, slug."),
        "{}",
        wrong.stderr
    );
    assert_eq!(right.stderr, "");
    assert_eq!(no_record.stderr, "");
}

#[test]
fn an_empty_environment_of_a_deploy_is_a_usage_error() {
    let run = Cli::new()
        .args([
            "deploys",
            "new",
            "--release",
            "a",
            "--env",
            "",
            "--project",
            "3",
            "--dry-run",
        ])
        .run_blocking();

    assert_eq!(run.code, Some(2), "{run:?}");
}

#[test]
fn the_help_puts_the_global_flags_after_the_flags_of_the_command() {
    let run = Cli::new().args(["issues", "list", "--help"]).run_blocking();

    let (own, global) = run
        .stdout
        .split_once("Global options:")
        .expect("a part for the global flags");
    for flag in ["--status", "--cursor"] {
        assert!(own.contains(flag), "{flag}");
    }
    for flag in ["--url ", "--token ", "--json", "--verbose"] {
        assert!(global.contains(flag) && !own.contains(flag), "{flag}");
    }
}
