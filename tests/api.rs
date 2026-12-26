//! The `mothtrap api` command against a fake Mothtrap server.

mod support;

use serde_json::{Value, json};
use wiremock::matchers::{bearer_token, body_json, header, method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, ResponseTemplate};

use support::{Cli, TOKEN};

fn json_response(status: u16, body: &Value) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(body)
}

async fn server_with(status: u16, body: Value) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/projects/1"))
        .respond_with(json_response(status, &body))
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn each_status_maps_to_its_exit_code() {
    let cases = [
        (401, json!({"message": "Unauthenticated."}), 11, "token_rejected"),
        (
            403,
            json!({"message": "This token does not have the projects:read ability."}),
            12,
            "missing_ability",
        ),
        (
            403,
            json!({"message": "This action is unauthorized."}),
            13,
            "role_too_low",
        ),
        (404, json!({"message": "Not Found."}), 21, "not_found"),
        (409, json!({"message": "The release already exists."}), 3, "conflict"),
        (
            422,
            json!({"message": "The name field is required.", "errors": {"name": ["The name field is required."]}}),
            20,
            "validation_failed",
        ),
        (500, json!({"message": "Server Error"}), 30, "server_error"),
        (503, json!({}), 30, "server_error"),
    ];

    for (status, body, exit_code, code) in cases {
        let server = server_with(status, body).await;

        let run = Cli::new()
            .server(&server.uri())
            .args(["api", "GET", "/projects/1"])
            .run()
            .await;

        assert_eq!(run.code, Some(exit_code), "HTTP {status}: {run:?}");
        let envelope = run.json();
        assert_eq!(envelope["ok"], false, "HTTP {status}");
        assert_eq!(envelope["errors"][0]["code"], code, "HTTP {status}");
    }
}

#[tokio::test]
async fn a_network_error_exits_31() {
    // Port 9 (discard) on the loopback address has no listener in the test runs.
    let run = Cli::new()
        .env("MOTHTRAP_URL", "http://127.0.0.1:9")
        .env("MOTHTRAP_TOKEN", TOKEN)
        .args(["api", "GET", "/projects"])
        .run()
        .await;

    assert_eq!(run.code, Some(31), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "network_error");
}

#[tokio::test]
async fn a_403_names_the_missing_ability_in_fix() {
    let server = server_with(
        403,
        json!({"message": "This token does not have the projects:read ability."}),
    )
    .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["api", "GET", "/projects/1"])
        .run()
        .await;

    let fix = run.json()["errors"][0]["fix"].as_str().unwrap_or_default().to_owned();
    assert!(fix.contains("projects:read"), "{fix}");
}

#[tokio::test]
async fn a_422_lists_each_field_error() {
    let server = server_with(
        422,
        json!({
            "message": "The name field is required. (and 1 more error)",
            "errors": {"name": ["The name field is required."], "platform": ["The platform is invalid."]}
        }),
    )
    .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["api", "GET", "/projects/1"])
        .run()
        .await;

    assert_eq!(run.code, Some(20));
    let messages: Vec<String> = run.json()["errors"]
        .as_array()
        .expect("errors is a list")
        .iter()
        .map(|error| error["message"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        messages,
        [
            "name: The name field is required.",
            "platform: The platform is invalid."
        ]
    );
}

#[tokio::test]
async fn a_429_retries_after_retry_after_and_then_succeeds() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/projects"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "0"))
        .up_to_n_times(2)
        .expect(2)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/v1/projects"))
        .respond_with(json_response(200, &json!({"data": [], "meta": {"next_cursor": null}})))
        .expect(1)
        .with_priority(2)
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["api", "GET", "/projects"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(run.json()["ok"], true);
}

#[tokio::test]
async fn a_429_that_does_not_stop_exits_32_after_3_tries() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/projects"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "0"))
        .expect(3)
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["api", "GET", "/projects"])
        .run()
        .await;

    assert_eq!(run.code, Some(32), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "rate_limited");
}

#[tokio::test]
async fn a_long_retry_after_stops_at_once_with_exit_32() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/projects"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "3600"))
        .expect(1)
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["api", "GET", "/projects"])
        .run()
        .await;

    assert_eq!(run.code, Some(32), "{run:?}");
    let fix = run.json()["errors"][0]["fix"].as_str().unwrap_or_default().to_owned();
    assert!(fix.contains("3600"), "{fix}");
}

#[tokio::test]
async fn the_success_envelope_matches_the_snapshot() {
    let server = server_with(200, json!({"data": {"id": 1, "name": "Shop", "slug": "shop"}})).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["api", "GET", "/projects/1"])
        .run()
        .await;

    assert_eq!(run.code, Some(0));
    insta::assert_snapshot!(run.stdout, @r#"{"ok":true,"command":"client.api","schema":1,"data":{"data":{"id":1,"name":"Shop","slug":"shop"}},"errors":[]}"#);
}

#[tokio::test]
async fn the_error_envelope_matches_the_snapshot() {
    let server = server_with(404, json!({"message": "Not Found."})).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["api", "GET", "/projects/1"])
        .run()
        .await;

    assert_eq!(run.code, Some(21));
    insta::assert_snapshot!(run.stdout, @r#"{"ok":false,"command":"client.api","schema":1,"data":null,"errors":[{"code":"not_found","message":"The server did not find /projects/1 (HTTP 404).","fix":"Check the id in the path. A record of another organization also gives 404.","next":null}]}"#);
}

#[tokio::test]
async fn stdout_holds_only_the_envelope_and_messages_go_to_stderr() {
    let server = server_with(200, json!({"data": {"id": 1}})).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["--verbose", "api", "GET", "/projects/1"])
        .run()
        .await;

    assert_eq!(run.code, Some(0));
    assert_eq!(run.stdout.lines().count(), 1, "{:?}", run.stdout);
    assert_eq!(run.json()["data"]["data"]["id"], 1);
    assert!(run.stderr.contains("GET"), "{}", run.stderr);
}

#[tokio::test]
async fn the_request_has_the_token_the_user_agent_and_the_accept_header() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects"))
        .and(bearer_token(TOKEN))
        .and(header(
            "user-agent",
            concat!("mothtrap-cli/", env!("CARGO_PKG_VERSION")),
        ))
        .and(header("accept", "application/json"))
        .respond_with(json_response(200, &json!({"data": []})))
        .expect(1)
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["api", "get", "projects"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
}

#[tokio::test]
async fn the_path_can_start_with_api_v1() {
    let server = server_with(200, json!({"data": {"id": 1}})).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["api", "GET", "/api/v1/projects/1"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
}

#[tokio::test]
async fn a_full_url_as_the_path_is_a_usage_error() {
    let run = Cli::new()
        .server("http://127.0.0.1:9")
        .args(["api", "GET", "https://example.com/api/v1/projects"])
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "invalid_path");
}

#[tokio::test]
async fn an_unknown_method_is_a_usage_error() {
    let run = Cli::new()
        .server("http://127.0.0.1:9")
        .args(["api", "FETCH", "/projects"])
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "invalid_method");
}

#[tokio::test]
async fn data_is_sent_as_a_json_body() {
    let server = MockServer::start().await;
    Mock::given(method("PATCH"))
        .and(path("/api/v1/issues/5"))
        .and(header("content-type", "application/json"))
        .and(body_json(json!({"status": "resolved"})))
        .respond_with(json_response(200, &json!({"data": {"id": 5, "status": "resolved"}})))
        .expect(1)
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["api", "PATCH", "/issues/5", "-d", r#"{"status":"resolved"}"#])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(run.json()["data"]["data"]["status"], "resolved");
}

#[tokio::test]
async fn data_can_come_from_a_file() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/issues/5/comments"))
        .and(body_json(json!({"body": "Fixed in abc123."})))
        .respond_with(json_response(201, &json!({"data": {"id": 9}})))
        .expect(1)
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().expect("a temp dir");
    let file = dir.path().join("comment.json");
    std::fs::write(&file, r#"{"body": "Fixed in abc123."}"#).expect("write the file");

    let run = Cli::new()
        .server(&server.uri())
        .args(["api", "POST", "/issues/5/comments", "--data"])
        .args([format!("@{}", file.display())])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
}

#[tokio::test]
async fn data_can_come_from_stdin() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/issues/5/comments"))
        .and(body_json(json!({"body": "From stdin."})))
        .respond_with(json_response(201, &json!({"data": {"id": 9}})))
        .expect(1)
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["api", "POST", "/issues/5/comments", "-d", "-"])
        .stdin(r#"{"body": "From stdin."}"#)
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
}

#[tokio::test]
async fn a_missing_data_file_exits_40() {
    let run = Cli::new()
        .server("http://127.0.0.1:9")
        .args(["api", "POST", "/issues/5/comments", "-d", "@/no/such/file.json"])
        .run()
        .await;

    assert_eq!(run.code, Some(40), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "file_error");
}

#[tokio::test]
async fn data_that_is_not_json_is_a_usage_error() {
    let run = Cli::new()
        .server("http://127.0.0.1:9")
        .args(["api", "POST", "/issues/5/comments", "-d", "status=resolved"])
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "invalid_data");
}

#[tokio::test]
async fn paginate_follows_the_cursor() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/projects/1/issues"))
        .and(query_param("status", "all"))
        .and(query_param_is_missing("cursor"))
        .respond_with(json_response(
            200,
            &json!({"data": [{"id": 1}, {"id": 2}], "meta": {"per_page": 2, "next_cursor": "c2", "prev_cursor": null}}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/v1/projects/1/issues"))
        .and(query_param("status", "all"))
        .and(query_param("cursor", "c2"))
        .respond_with(json_response(
            200,
            &json!({"data": [{"id": 3}], "meta": {"per_page": 2, "next_cursor": null, "prev_cursor": "c1"}}),
        ))
        .expect(1)
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["api", "GET", "/projects/1/issues?status=all", "--paginate"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let data = &run.json()["data"];
    assert_eq!(data["data"], json!([{"id": 1}, {"id": 2}, {"id": 3}]));
    assert_eq!(data["meta"]["next_cursor"], Value::Null);
}

#[tokio::test]
async fn paginate_needs_get() {
    let run = Cli::new()
        .server("http://127.0.0.1:9")
        .args(["api", "POST", "/projects", "--paginate"])
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
}

#[tokio::test]
async fn fields_selects_the_fields_of_each_record() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/projects"))
        .respond_with(json_response(
            200,
            &json!({"data": [{"id": 1, "name": "Shop", "slug": "shop"}, {"id": 2, "name": "Blog", "slug": "blog"}], "meta": {"next_cursor": null}}),
        ))
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["api", "GET", "/projects", "--fields", "id,slug"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(
        run.json()["data"]["data"],
        json!([{"id": 1, "slug": "shop"}, {"id": 2, "slug": "blog"}])
    );
}

#[tokio::test]
async fn the_token_never_shows_in_the_output_even_with_verbose() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/projects"))
        .respond_with(json_response(401, &json!({"message": "Unauthenticated."})))
        .mount(&server)
        .await;

    for args in [
        vec!["--verbose", "api", "GET", "/projects"],
        vec!["--verbose", "--token", TOKEN, "api", "GET", "/projects"],
        vec!["--verbose", "--json", "api", "GET", "/projects"],
    ] {
        let run = Cli::new().server(&server.uri()).args(args.clone()).run().await;

        assert_eq!(run.code, Some(11), "{args:?}: {run:?}");
        assert!(!run.stderr.is_empty(), "verbose writes to stderr");
        for (stream, text) in [("stdout", &run.stdout), ("stderr", &run.stderr)] {
            assert!(!text.contains(TOKEN), "{stream} has the token: {text}");
            assert!(!text.contains("not-real"), "{stream} has part of the token: {text}");
        }
    }
}

#[tokio::test]
async fn the_server_version_header_shows_with_verbose() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/projects"))
        .respond_with(json_response(200, &json!({"data": []})).insert_header("Mothtrap-Version", "0.7.0"))
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["--verbose", "api", "GET", "/projects"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert!(run.stderr.contains("0.7.0"), "{}", run.stderr);
}

#[tokio::test]
async fn no_token_exits_10_with_the_login_command_in_next() {
    let run = Cli::new()
        .env("MOTHTRAP_URL", "http://127.0.0.1:9")
        .args(["api", "GET", "/projects"])
        .run()
        .await;

    assert_eq!(run.code, Some(10), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "no_token");
    assert_eq!(error["next"], "mothtrap auth login");
}

#[tokio::test]
async fn no_url_exits_10() {
    let run = Cli::new()
        .env("MOTHTRAP_TOKEN", TOKEN)
        .args(["api", "GET", "/projects"])
        .run()
        .await;

    assert_eq!(run.code, Some(10), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "no_url");
}

#[tokio::test]
async fn with_no_tty_there_is_no_prompt_and_no_color() {
    // stdin, stdout and stderr are pipes. With no token, the command must not
    // wait for input. It must stop at once with exit 10 and no escape codes.
    let run = Cli::new()
        .env("MOTHTRAP_URL", "http://127.0.0.1:9")
        .args(["api", "GET", "/projects"])
        .stdin("")
        .run()
        .await;

    assert_eq!(run.code, Some(10), "{run:?}");
    assert!(!run.stdout.contains('\u{1b}'), "{:?}", run.stdout);
    assert!(!run.stderr.contains('\u{1b}'), "{:?}", run.stderr);
}

#[tokio::test]
async fn the_flag_wins_over_the_env_and_the_env_wins_over_the_project_file() {
    let flag_server = server_with(200, json!({"data": {"from": "flag"}})).await;
    let env_server = server_with(200, json!({"data": {"from": "env"}})).await;
    let file_server = server_with(200, json!({"data": {"from": "file"}})).await;
    let repo = tempfile::tempdir().expect("a temp dir");
    std::fs::write(
        repo.path().join(".mothtrap.json"),
        json!({"url": file_server.uri(), "project": "shop"}).to_string(),
    )
    .expect("write the project file");
    // The login confirms the URL of the project file.
    let home = tempfile::tempdir().expect("a temp dir");
    let login = support::config_file(home.path());
    std::fs::create_dir_all(login.parent().expect("a parent")).expect("the config dir");
    std::fs::write(&login, format!("url = \"{}\"\n", file_server.uri())).expect("write the config file");
    let nested = repo.path().join("src").join("app");
    std::fs::create_dir_all(&nested).expect("a nested dir");

    let from = |run: &support::Run| {
        run.json()["data"]["data"]["from"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };

    let run = Cli::new()
        .home_at(home.path())
        .cwd(&nested)
        .env("MOTHTRAP_TOKEN", TOKEN)
        .args(["api", "GET", "/projects/1"])
        .run()
        .await;
    assert_eq!(from(&run), "file", "{run:?}");

    let run = Cli::new()
        .home_at(home.path())
        .cwd(&nested)
        .env("MOTHTRAP_TOKEN", TOKEN)
        .env("MOTHTRAP_URL", &env_server.uri())
        .args(["api", "GET", "/projects/1"])
        .run()
        .await;
    assert_eq!(from(&run), "env", "{run:?}");

    let run = Cli::new()
        .home_at(home.path())
        .cwd(&nested)
        .env("MOTHTRAP_TOKEN", TOKEN)
        .env("MOTHTRAP_URL", &env_server.uri())
        .args(["--url", &flag_server.uri(), "api", "GET", "/projects/1"])
        .run()
        .await;
    assert_eq!(from(&run), "flag", "{run:?}");
}

#[tokio::test]
async fn the_user_config_file_gives_the_url_and_the_token() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/projects"))
        .and(bearer_token(TOKEN))
        .respond_with(json_response(200, &json!({"data": []})))
        .expect(1)
        .mount(&server)
        .await;
    let cli = Cli::new();
    let dir = cli.home().join(".config").join("mothtrap");
    std::fs::create_dir_all(&dir).expect("the config dir");
    std::fs::write(
        dir.join("config.toml"),
        format!("url = \"{}\"\ntoken = \"{TOKEN}\"\n", server.uri()),
    )
    .expect("write the config file");

    let run = cli.args(["api", "GET", "/projects"]).run().await;

    assert_eq!(run.code, Some(0), "{run:?}");
}

#[tokio::test]
async fn the_stored_token_never_goes_to_another_url() {
    let stored = MockServer::start().await;
    let other = MockServer::start().await;
    Mock::given(path("/api/v1/projects"))
        .respond_with(json_response(200, &json!({"data": []})))
        .expect(0)
        .mount(&other)
        .await;
    let cli = Cli::new();
    let dir = cli.home().join(".config").join("mothtrap");
    std::fs::create_dir_all(&dir).expect("the config dir");
    std::fs::write(
        dir.join("config.toml"),
        format!("url = \"{}\"\ntoken = \"{TOKEN}\"\n", stored.uri()),
    )
    .expect("write the config file");

    let run = cli.args(["--url", &other.uri(), "api", "GET", "/projects"]).run().await;

    assert_eq!(run.code, Some(10), "{run:?}");
}

#[tokio::test]
async fn http_proxy_from_the_env_is_used() {
    let proxy = MockServer::start().await;
    Mock::given(path("/api/v1/projects"))
        .respond_with(json_response(200, &json!({"data": [{"via": "proxy"}]})))
        .expect(1)
        .mount(&proxy)
        .await;

    let run = Cli::new()
        .env("MOTHTRAP_URL", "http://mothtrap.invalid")
        .env("MOTHTRAP_TOKEN", TOKEN)
        .env("HTTP_PROXY", &proxy.uri())
        .args(["api", "GET", "/projects"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(run.json()["data"]["data"][0]["via"], "proxy");
}

#[tokio::test]
async fn quiet_hides_the_retry_message() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/projects"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "0"))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/v1/projects"))
        .respond_with(json_response(200, &json!({"data": []})))
        .with_priority(2)
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["--quiet", "api", "GET", "/projects"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(run.stderr, "");
}
