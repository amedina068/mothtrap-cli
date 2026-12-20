//! `mothtrap auth login`, `auth status` and `auth logout` against a fake
//! Mothtrap server.

mod support;

use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use wiremock::matchers::{bearer_token, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use support::{Cli, TOKEN, config_file};

/// The `GET /api/v1/me` answer of server slice S1.
fn me_body(abilities: &[&str], expires_at: Option<&str>) -> Value {
    json!({"data": {
        "user": {"id": 7, "name": "Ana QA", "email": "ana@example.com"},
        "organizations": [{"id": 1, "name": "Acme", "slug": "acme", "role": "owner"}],
        "token": {
            "id": 7,
            "name": "laptop",
            "abilities": abilities,
            "expires_at": expires_at,
            "last_used_at": null,
        },
        "server": {"version": "0.7.0", "protocol": "1.2"},
    }})
}

const ALL_ABILITIES: [&str; 6] = [
    "projects:read",
    "projects:write",
    "issues:read",
    "issues:write",
    "releases:read",
    "releases:write",
];

async fn mount_me(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/api/v1/me"))
        .and(bearer_token(TOKEN))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Mothtrap-Version", "0.7.0")
                .set_body_json(me_body(&ALL_ABILITIES, Some("2027-03-19T10:00:00Z"))),
        )
        .mount(server)
        .await;
}

async fn mount_me_status(server: &MockServer, status: u16, body: &Value) {
    Mock::given(method("GET"))
        .and(path("/api/v1/me"))
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
        .mount(server)
        .await;
}

fn write_config(home: &Path, text: &str) {
    let file = config_file(home);
    fs::create_dir_all(file.parent().expect("a parent")).expect("the config dir");
    fs::write(&file, text).expect("write the config file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("chmod");
    }
}

// ---- auth login ----

#[tokio::test]
async fn login_hints_at_skills_install_on_stderr_only() {
    let server = MockServer::start().await;
    mount_me(&server).await;

    let run = Cli::new()
        .args(["auth", "login", "--url", &server.uri(), "--with-token"])
        .stdin(&format!("{TOKEN}\n"))
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let hints = run
        .stderr
        .lines()
        .filter(|line| line.contains("mothtrap skills install"))
        .count();
    assert_eq!(hints, 1, "{}", run.stderr);
    assert!(!run.stdout.contains("skills"), "{}", run.stdout);
    let data = &run.json()["data"];
    assert!(data.get("hint").is_none(), "{data}");
}

#[tokio::test]
async fn login_with_quiet_gives_no_hint() {
    let server = MockServer::start().await;
    mount_me(&server).await;

    let run = Cli::new()
        .args(["auth", "login", "--url", &server.uri(), "--with-token", "--quiet"])
        .stdin(&format!("{TOKEN}\n"))
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert!(!run.stderr.contains("skills install"), "{}", run.stderr);
}

#[tokio::test]
async fn login_checks_the_token_and_stores_it_with_mode_600() {
    let server = MockServer::start().await;
    mount_me(&server).await;
    let home = tempfile::tempdir().expect("a temp dir");

    let run = Cli::new()
        .home_at(home.path())
        .args(["auth", "login", "--url", &format!("{}/", server.uri()), "--with-token"])
        .stdin(&format!("{TOKEN}\n"))
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["command"], "client.auth.login");
    let data = &envelope["data"];
    assert_eq!(data["url"], server.uri());
    assert_eq!(data["user"]["email"], "ana@example.com");
    assert_eq!(data["organizations"][0]["slug"], "acme");
    assert_eq!(data["token"]["name"], "laptop");
    assert_eq!(data["token"]["abilities"].as_array().map(Vec::len), Some(6));
    assert_eq!(data["token"]["expires_at"], "2027-03-19T10:00:00Z");
    assert_eq!(data["server"]["version"], "0.7.0");
    assert!(!run.stdout.contains(TOKEN), "{}", run.stdout);

    let file = config_file(home.path());
    let text = fs::read_to_string(&file).expect("the config file");
    assert!(text.contains(TOKEN), "the file holds the token");
    assert!(text.contains(&server.uri()), "the file holds the URL");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&file).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{mode:o}");
    }
}

#[tokio::test]
async fn login_trims_the_line_breaks_around_the_token() {
    let server = MockServer::start().await;
    mount_me(&server).await;
    let home = tempfile::tempdir().expect("a temp dir");

    let run = Cli::new()
        .home_at(home.path())
        .args(["auth", "login", "--url", &server.uri(), "--with-token"])
        .stdin(&format!("  {TOKEN}\r\n\n\n"))
        .run()
        .await;

    // The fake server answers only for the exact token.
    assert_eq!(run.code, Some(0), "{run:?}");
    let text = fs::read_to_string(config_file(home.path())).expect("the config file");
    assert!(text.contains(&format!("\"{TOKEN}\"")), "the stored token has no spaces");
}

#[tokio::test]
async fn login_with_a_rejected_token_exits_11_and_stores_nothing() {
    let server = MockServer::start().await;
    mount_me_status(&server, 401, &json!({"message": "Unauthenticated."})).await;
    let home = tempfile::tempdir().expect("a temp dir");

    let run = Cli::new()
        .home_at(home.path())
        .args(["auth", "login", "--url", &server.uri(), "--with-token"])
        .stdin(TOKEN)
        .run()
        .await;

    assert_eq!(run.code, Some(11), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "token_rejected");
    assert_eq!(error["next"], format!("{}/settings/tokens", server.uri()));
    assert!(!config_file(home.path()).exists(), "no config file");
}

#[tokio::test]
async fn login_on_a_server_older_than_v0_7_0_exits_33_and_stores_nothing() {
    let server = MockServer::start().await;
    mount_me_status(&server, 404, &json!({"message": "Not Found"})).await;
    let home = tempfile::tempdir().expect("a temp dir");

    let run = Cli::new()
        .home_at(home.path())
        .args(["auth", "login", "--url", &server.uri(), "--with-token"])
        .stdin(TOKEN)
        .run()
        .await;

    assert_eq!(run.code, Some(33), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "server_too_old");
    assert!(
        error["message"].as_str().is_some_and(|text| text.contains("v0.7.0")),
        "{error}"
    );
    assert!(!config_file(home.path()).exists(), "no config file");
}

#[tokio::test]
async fn login_with_an_instance_admin_token_exits_12() {
    let server = MockServer::start().await;
    mount_me_status(
        &server,
        403,
        &json!({"message": "This token does not have a product ability."}),
    )
    .await;
    let home = tempfile::tempdir().expect("a temp dir");

    let run = Cli::new()
        .home_at(home.path())
        .args(["auth", "login", "--url", &server.uri(), "--with-token"])
        .stdin(TOKEN)
        .run()
        .await;

    assert_eq!(run.code, Some(12), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "no_product_ability");
    assert!(!config_file(home.path()).exists(), "no config file");
}

#[tokio::test]
async fn login_with_no_token_and_no_terminal_exits_15_with_the_token_page() {
    let server = MockServer::start().await;
    let home = tempfile::tempdir().expect("a temp dir");
    let page = format!("{}/settings/tokens", server.uri());

    let no_flag = Cli::new()
        .home_at(home.path())
        .args(["auth", "login", "--url", &server.uri()])
        .stdin(TOKEN)
        .run()
        .await;
    let empty_stdin = Cli::new()
        .home_at(home.path())
        .args(["auth", "login", "--url", &server.uri(), "--with-token", "--no-input"])
        .stdin("\n")
        .run()
        .await;

    for run in [&no_flag, &empty_stdin] {
        assert_eq!(run.code, Some(15), "{run:?}");
        let error = &run.json()["errors"][0];
        assert_eq!(error["code"], "person_must_act");
        assert_eq!(error["next"], page);
        assert!(
            error["fix"].as_str().is_some_and(|fix| fix.contains("--with-token")),
            "{error}"
        );
    }
    assert!(
        server.received_requests().await.expect("requests").is_empty(),
        "no request without a token"
    );
    assert!(!config_file(home.path()).exists(), "no config file");
}

#[tokio::test]
async fn login_with_no_url_exits_2() {
    let run = Cli::new()
        .args(["auth", "login", "--with-token"])
        .stdin(TOKEN)
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "no_url");
}

#[tokio::test]
async fn login_refuses_the_token_flag() {
    let server = MockServer::start().await;

    let run = Cli::new()
        .args(["auth", "login", "--url", &server.uri(), "--token", TOKEN])
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "token_flag_not_allowed");
    assert!(!run.stdout.contains(TOKEN), "{}", run.stdout);
}

#[tokio::test]
async fn the_token_never_shows_with_verbose() {
    let server = MockServer::start().await;
    mount_me(&server).await;
    let other = MockServer::start().await;
    mount_me_status(&other, 401, &json!({"message": "Unauthenticated."})).await;
    let home = tempfile::tempdir().expect("a temp dir");

    let login = Cli::new()
        .home_at(home.path())
        .args(["auth", "login", "--url", &server.uri(), "--with-token", "--verbose"])
        .stdin(TOKEN)
        .run()
        .await;
    let status = Cli::new()
        .home_at(home.path())
        .args(["auth", "status", "--verbose"])
        .run()
        .await;
    let rejected = Cli::new()
        .args(["auth", "login", "--url", &other.uri(), "--with-token", "--verbose"])
        .stdin(TOKEN)
        .run()
        .await;

    assert_eq!(login.code, Some(0), "{login:?}");
    assert_eq!(status.code, Some(0), "{status:?}");
    assert_eq!(rejected.code, Some(11), "{rejected:?}");
    for run in [&login, &status, &rejected] {
        assert!(run.stderr.contains("GET"), "verbose shows the requests: {}", run.stderr);
        assert!(!run.stderr.contains("not-real"), "{}", run.stderr);
        assert!(!run.stdout.contains("not-real"), "{}", run.stdout);
    }
}

// ---- auth status ----

#[tokio::test]
async fn status_shows_the_sources_and_masks_the_token() {
    let server = MockServer::start().await;
    mount_me(&server).await;
    let home = tempfile::tempdir().expect("a temp dir");
    write_config(
        home.path(),
        &format!("url = \"{}\"\ntoken = \"{TOKEN}\"\n", server.uri()),
    );

    let run = Cli::new()
        .home_at(home.path())
        .env("MOTHTRAP_PROJECT", "shop")
        .args(["auth", "status"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert!(!run.stdout.contains("not-real"), "{}", run.stdout);
    let envelope = run.json();
    assert_eq!(envelope["command"], "client.auth.status");
    let data = &envelope["data"];
    let file = config_file(home.path()).display().to_string();
    assert_eq!(data["url"], server.uri());
    assert_eq!(data["source"]["url"], json!({"kind": "user_file", "from": file}));
    assert_eq!(data["source"]["token"], json!({"kind": "user_file", "from": file}));
    assert_eq!(
        data["source"]["project"],
        json!({"kind": "env", "from": "MOTHTRAP_PROJECT"})
    );
    assert_eq!(data["project"], "shop");
    assert_eq!(data["token"]["hint"], "7|••••0001");
    assert_eq!(data["token"]["name"], "laptop");
    assert_eq!(data["user"]["id"], 7);
    assert_eq!(data["organizations"][0]["role"], "owner");
    assert_eq!(data["server"]["version"], "0.7.0");
}

#[tokio::test]
async fn status_with_no_token_exits_10() {
    let server = MockServer::start().await;

    let run = Cli::new()
        .env("MOTHTRAP_URL", &server.uri())
        .args(["auth", "status"])
        .run()
        .await;

    assert_eq!(run.code, Some(10), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], false);
    assert_eq!(envelope["data"]["url"], server.uri());
    assert_eq!(
        envelope["data"]["source"]["url"],
        json!({"kind": "env", "from": "MOTHTRAP_URL"})
    );
    assert_eq!(envelope["errors"][0]["code"], "no_token");
    assert_eq!(envelope["errors"][0]["next"], "mothtrap auth login");
}

#[tokio::test]
async fn status_with_a_rejected_token_exits_11_and_names_the_source() {
    let server = MockServer::start().await;
    mount_me_status(&server, 401, &json!({"message": "Unauthenticated."})).await;

    let run = Cli::new().server(&server.uri()).args(["auth", "status"]).run().await;

    assert_eq!(run.code, Some(11), "{run:?}");
    let envelope = run.json();
    assert_eq!(
        envelope["data"]["source"]["token"],
        json!({"kind": "env", "from": "MOTHTRAP_TOKEN"})
    );
    assert_eq!(envelope["data"]["user"], Value::Null);
    assert_eq!(envelope["errors"][0]["code"], "token_rejected");
}

#[tokio::test]
async fn status_on_an_old_server_exits_33() {
    let server = MockServer::start().await;
    mount_me_status(&server, 404, &json!({"message": "Not Found"})).await;

    let run = Cli::new().server(&server.uri()).args(["auth", "status"]).run().await;

    assert_eq!(run.code, Some(33), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "server_too_old");
}

// ---- auth logout ----

#[tokio::test]
async fn logout_removes_the_stored_token_and_is_idempotent() {
    let home = tempfile::tempdir().expect("a temp dir");
    let url = "https://errors.example.com";
    write_config(home.path(), &format!("url = \"{url}\"\ntoken = \"{TOKEN}\"\n"));

    let first = Cli::new().home_at(home.path()).args(["auth", "logout"]).run().await;
    let second = Cli::new().home_at(home.path()).args(["auth", "logout"]).run().await;

    assert_eq!(first.code, Some(0), "{first:?}");
    assert_eq!(first.json()["command"], "client.auth.logout");
    assert_eq!(first.json()["data"], json!({"url": url, "removed": true}));
    assert_eq!(second.code, Some(0), "{second:?}");
    assert_eq!(second.json()["data"], json!({"url": url, "removed": false}));
    let text = fs::read_to_string(config_file(home.path())).expect("the config file");
    assert!(!text.contains(TOKEN), "{text}");
    assert!(text.contains(url), "the URL stays: {text}");
}

#[tokio::test]
async fn logout_keeps_the_token_of_another_url() {
    let home = tempfile::tempdir().expect("a temp dir");
    write_config(
        home.path(),
        &format!("url = \"https://errors.example.com\"\ntoken = \"{TOKEN}\"\n"),
    );

    let run = Cli::new()
        .home_at(home.path())
        .args(["auth", "logout", "--url", "https://other.example.com"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(
        run.json()["data"],
        json!({"url": "https://other.example.com", "removed": false})
    );
    let text = fs::read_to_string(config_file(home.path())).expect("the config file");
    assert!(text.contains(TOKEN), "the other token stays");
}

#[tokio::test]
async fn logout_with_no_config_file_changes_nothing() {
    let home = tempfile::tempdir().expect("a temp dir");

    let run = Cli::new().home_at(home.path()).args(["auth", "logout"]).run().await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(run.json()["data"], json!({"url": null, "removed": false}));
    assert!(!config_file(home.path()).exists());
}
