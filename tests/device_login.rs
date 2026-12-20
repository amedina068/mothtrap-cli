//! `mothtrap auth login` with the device login of server v0.8.0 (server
//! slice S10) against a fake Mothtrap server.
//!
//! `MOTHTRAP_CLI_TEST_FAKE_SLEEP=1` makes the poll waits count time without a
//! real wait, so no test waits real seconds. `MOTHTRAP_BROWSER` names a fake
//! opener script that writes the URL to a file.

mod support;

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use wiremock::matchers::{bearer_token, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use support::{Cli, Run, config_file};

/// The token that the fake server gives after the approval. It is not a real token.
const DEVICE_TOKEN: &str = "9|device-token-not-real-0002";

/// The device code of the fake server. It is not a real code.
const DEVICE_CODE: &str = "dc0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKL";

const USER_CODE: &str = "BCDF-GHJK";

const FAKE_SLEEP: &str = "MOTHTRAP_CLI_TEST_FAKE_SLEEP";

/// The `GET /api/v1/me` answer for the device token.
fn me_body(version: &str, token_id: u64) -> Value {
    json!({"data": {
        "user": {"id": 7, "name": "Ana QA", "email": "ana@example.com"},
        "organizations": [{"id": 1, "name": "Acme", "slug": "acme", "role": "owner"}],
        "token": {
            "id": token_id,
            "name": "mothtrap-cli on laptop",
            "abilities": ["issues:read", "issues:write"],
            "expires_at": "2027-03-19T10:00:00Z",
            "last_used_at": null,
        },
        "server": {"version": version, "protocol": "1.2"},
    }})
}

/// A fake server with the version `version`. `GET /api/v1/me` with no token
/// answers 401 with the `Mothtrap-Version` header, and with the device token
/// it answers the user.
async fn server_of(version: &str) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/me"))
        .and(bearer_token(DEVICE_TOKEN))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Mothtrap-Version", version)
                .set_body_json(me_body(version, 9)),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/me"))
        .respond_with(
            ResponseTemplate::new(401)
                .insert_header("Mothtrap-Version", version)
                .set_body_json(json!({"message": "Unauthenticated."})),
        )
        .with_priority(5)
        .mount(&server)
        .await;
    server
}

/// Mounts `POST /api/v1/auth/device` with `expires_in` and `interval`.
async fn mount_device(server: &MockServer, expires_in: u64, interval: u64) {
    let page = format!("{}/device", server.uri());
    Mock::given(method("POST"))
        .and(path("/api/v1/auth/device"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "device_code": DEVICE_CODE,
            "user_code": USER_CODE,
            "verification_uri": page,
            "verification_uri_complete": format!("{page}?code={USER_CODE}"),
            "expires_in": expires_in,
            "interval": interval,
        })))
        .mount(server)
        .await;
}

/// Mounts one poll answer of `POST /api/v1/auth/token` for the next `times`
/// polls. The fake server uses the mounts in their order.
async fn mount_poll_error(server: &MockServer, error: &str, times: u64) {
    Mock::given(method("POST"))
        .and(path("/api/v1/auth/token"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": error,
            "error_description": format!("The fake server says {error}."),
        })))
        .up_to_n_times(times)
        .mount(server)
        .await;
}

async fn mount_poll_token(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path("/api/v1/auth/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": DEVICE_TOKEN,
            "token_type": "Bearer",
            "expires_in": 7_776_000,
            "token": {
                "id": 9,
                "name": "mothtrap-cli on laptop",
                "abilities": ["issues:read", "issues:write"],
                "expires_at": "2027-03-19T10:00:00Z",
            },
        })))
        .mount(server)
        .await;
}

/// A device login run with the fake sleep.
fn device_login(server: &MockServer, home: &Path) -> Cli {
    Cli::new()
        .home_at(home)
        .env(FAKE_SLEEP, "1")
        .args(["auth", "login", "--url", &server.uri(), "--device"])
}

/// The bodies of the requests to `route`, in order.
async fn bodies(server: &MockServer, route: &str) -> Vec<Value> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|request| request.url.path() == route)
        .map(|request| serde_json::from_slice(&request.body).unwrap_or(Value::Null))
        .collect()
}

/// The JSON progress line of the device code on stderr.
fn progress(run: &Run) -> Value {
    run.stderr
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|value| value["event"] == "device_code")
        .unwrap_or_else(|| panic!("no device_code progress line on stderr: {}", run.stderr))
}

/// The waits of the poll loop, from the `--verbose` lines.
fn waits(run: &Run) -> Vec<u64> {
    run.stderr
        .lines()
        .filter_map(|line| line.strip_prefix("The CLI waits "))
        .filter_map(|rest| rest.split(' ').next())
        .filter_map(|seconds| seconds.parse().ok())
        .collect()
}

fn assert_mode_600(file: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(file).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{mode:o}");
    }
    #[cfg(not(unix))]
    let _ = file;
}

/// Waits on the test thread.
fn pause(time: Duration) {
    #[expect(
        clippy::disallowed_methods,
        reason = "A short wait for a process that the CLI does not wait for."
    )]
    std::thread::sleep(time);
}

#[tokio::test]
async fn the_full_flow_stores_the_token_with_mode_600() {
    let server = server_of("0.8.0").await;
    mount_device(&server, 600, 5).await;
    mount_poll_error(&server, "authorization_pending", 2).await;
    mount_poll_token(&server).await;
    let home = tempfile::tempdir().expect("a temp dir");

    let run = device_login(&server, home.path()).run().await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], true);
    assert_eq!(envelope["command"], "client.auth.login");
    let data = &envelope["data"];
    assert_eq!(data["url"], server.uri());
    assert_eq!(data["user"]["email"], "ana@example.com");
    assert_eq!(data["token"]["id"], 9);
    assert_eq!(data["server"]["version"], "0.8.0");
    let file = config_file(home.path());
    assert_eq!(data["config_file"], file.display().to_string());
    let text = fs::read_to_string(&file).expect("the config file");
    assert!(text.contains(DEVICE_TOKEN), "the config file holds the token");
    assert!(text.contains(&server.uri()), "the config file holds the URL");
    assert_mode_600(&file);

    // The start request has the client name and no abilities.
    let starts = bodies(&server, "/api/v1/auth/device").await;
    assert_eq!(starts.len(), 1);
    let name = starts[0]["client_name"].as_str().expect("a client name");
    assert!(name.starts_with("mothtrap-cli on "), "{name}");
    assert!(name.len() > "mothtrap-cli on ".len(), "{name}");
    assert!(starts[0].get("abilities").is_none(), "{}", starts[0]);

    // Three polls with the device code and the grant type.
    let polls = bodies(&server, "/api/v1/auth/token").await;
    assert_eq!(polls.len(), 3);
    for poll in &polls {
        assert_eq!(poll["device_code"], DEVICE_CODE);
        assert_eq!(poll["grant_type"], "urn:ietf:params:oauth:grant-type:device_code");
    }

    // The code and the page go to stderr. The skills hint too.
    let line = progress(&run);
    assert_eq!(line["command"], "client.auth.login");
    assert_eq!(line["schema"], 1);
    assert_eq!(line["data"]["user_code"], USER_CODE);
    assert_eq!(
        line["data"]["verification_uri_complete"],
        format!("{}/device?code={USER_CODE}", server.uri())
    );
    assert_eq!(line["data"]["expires_in"], 600);
    assert!(!run.stdout.contains(USER_CODE), "{}", run.stdout);
    assert!(run.stderr.contains("mothtrap skills install"), "{}", run.stderr);
}

#[tokio::test]
async fn the_device_code_shows_even_with_quiet() {
    let server = server_of("0.8.0").await;
    mount_device(&server, 600, 5).await;
    mount_poll_token(&server).await;
    let home = tempfile::tempdir().expect("a temp dir");

    let run = device_login(&server, home.path()).args(["--quiet"]).run().await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(progress(&run)["data"]["user_code"], USER_CODE);
    assert!(!run.stderr.contains("skills install"), "{}", run.stderr);
}

#[tokio::test]
async fn slow_down_adds_5_seconds_to_the_interval_and_keeps_it() {
    let server = server_of("0.8.0").await;
    mount_device(&server, 600, 5).await;
    mount_poll_error(&server, "authorization_pending", 1).await;
    mount_poll_error(&server, "slow_down", 1).await;
    mount_poll_error(&server, "authorization_pending", 1).await;
    mount_poll_token(&server).await;
    let home = tempfile::tempdir().expect("a temp dir");

    let run = device_login(&server, home.path()).args(["--verbose"]).run().await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(waits(&run), [5, 5, 10, 10], "{}", run.stderr);
}

#[tokio::test]
async fn a_denied_login_exits_11_and_stores_nothing() {
    let server = server_of("0.8.0").await;
    mount_device(&server, 600, 5).await;
    mount_poll_error(&server, "authorization_pending", 1).await;
    mount_poll_error(&server, "access_denied", 1).await;
    let home = tempfile::tempdir().expect("a temp dir");

    let run = device_login(&server, home.path()).run().await;

    assert_eq!(run.code, Some(11), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "access_denied");
    assert!(!config_file(home.path()).exists(), "no config file");
}

#[tokio::test]
async fn an_expired_code_exits_15_with_the_command_to_run_again() {
    // The server says that the code expired.
    let server = server_of("0.8.0").await;
    mount_device(&server, 600, 5).await;
    mount_poll_error(&server, "expired_token", 1).await;
    let home = tempfile::tempdir().expect("a temp dir");
    let by_server = device_login(&server, home.path()).run().await;

    // The CLI stops at expires_in with no answer from the server.
    let slow = server_of("0.8.0").await;
    mount_device(&slow, 12, 5).await;
    mount_poll_error(&slow, "authorization_pending", 100).await;
    let by_clock = device_login(&slow, home.path()).run().await;

    for (run, uri) in [(&by_server, server.uri()), (&by_clock, slow.uri())] {
        assert_eq!(run.code, Some(15), "{run:?}");
        let error = &run.json()["errors"][0];
        assert_eq!(error["code"], "expired_token");
        assert_eq!(error["next"], format!("mothtrap auth login --url {uri} --device"));
    }
    assert_eq!(
        bodies(&slow, "/api/v1/auth/token").await.len(),
        2,
        "polls at 5 s and 10 s only"
    );
    assert!(!config_file(home.path()).exists(), "no config file");
}

#[tokio::test]
async fn invalid_grant_exits_15_to_start_again() {
    let server = server_of("0.8.0").await;
    mount_device(&server, 600, 5).await;
    mount_poll_error(&server, "invalid_grant", 1).await;
    let home = tempfile::tempdir().expect("a temp dir");

    let run = device_login(&server, home.path()).run().await;

    assert_eq!(run.code, Some(15), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "invalid_grant");
    assert_eq!(
        error["next"],
        format!("mothtrap auth login --url {} --device", server.uri())
    );
}

#[tokio::test]
async fn a_server_older_than_v0_8_0_exits_33_with_the_token_page() {
    let home = tempfile::tempdir().expect("a temp dir");
    for version in ["0.7.0", "0.7.9-beta.1"] {
        let server = server_of(version).await;
        mount_device(&server, 600, 5).await;

        let run = device_login(&server, home.path()).run().await;

        assert_eq!(run.code, Some(33), "{version}: {run:?}");
        let error = &run.json()["errors"][0];
        assert_eq!(error["code"], "server_too_old");
        assert!(
            error["message"].as_str().is_some_and(|text| text.contains("v0.8.0")),
            "{error}"
        );
        assert_eq!(error["next"], format!("{}/settings/tokens", server.uri()));
        assert!(
            bodies(&server, "/api/v1/auth/device").await.is_empty(),
            "{version}: no device request"
        );
    }

    // A server older than v0.7.0 sends no version header.
    let old = MockServer::start().await;
    let run = device_login(&old, home.path()).run().await;
    assert_eq!(run.code, Some(33), "{run:?}");
    assert!(!config_file(home.path()).exists(), "no config file");
}

#[tokio::test]
async fn with_no_terminal_and_no_device_flag_the_login_exits_15_as_in_v0_1() {
    let server = server_of("0.8.0").await;
    mount_device(&server, 600, 5).await;

    let run = Cli::new()
        .env(FAKE_SLEEP, "1")
        .args(["auth", "login", "--url", &server.uri()])
        .run()
        .await;

    assert_eq!(run.code, Some(15), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "person_must_act");
    assert_eq!(error["next"], format!("{}/settings/tokens", server.uri()));
    assert!(
        error["fix"].as_str().is_some_and(|fix| fix.contains("--device")),
        "{error}"
    );
    assert!(server.received_requests().await.expect("requests").is_empty());
}

#[tokio::test]
async fn name_and_abilities_go_to_the_start_request() {
    let server = server_of("0.8.0").await;
    mount_device(&server, 600, 5).await;
    mount_poll_token(&server).await;
    let home = tempfile::tempdir().expect("a temp dir");

    let run = device_login(&server, home.path())
        .args(["--name", "ci laptop", "--abilities", "issues:read, issues:write"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let starts = bodies(&server, "/api/v1/auth/device").await;
    assert_eq!(starts[0]["client_name"], "ci laptop");
    assert_eq!(starts[0]["abilities"], json!(["issues:read", "issues:write"]));
}

#[tokio::test]
async fn an_unknown_ability_exits_2() {
    let server = server_of("0.8.0").await;
    Mock::given(method("POST"))
        .and(path("/api/v1/auth/device"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": "invalid_scope",
            "error_description": "Unknown ability: issues:delete.",
        })))
        .mount(&server)
        .await;
    let home = tempfile::tempdir().expect("a temp dir");

    let run = device_login(&server, home.path())
        .args(["--abilities", "issues:delete"])
        .run()
        .await;

    assert_eq!(run.code, Some(2), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "invalid_abilities");
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|text| text.contains("issues:delete")),
        "{error}"
    );
}

#[tokio::test]
async fn the_device_flags_do_not_go_with_with_token() {
    let cases: [&[&str]; 4] = [
        &["--device"],
        &["--no-browser"],
        &["--name", "x"],
        &["--abilities", "issues:read"],
    ];
    for flags in cases {
        let run = Cli::new()
            .args(["auth", "login", "--url", "https://x.example", "--with-token"])
            .args(flags.iter().copied())
            .stdin("7|abc\n")
            .run()
            .await;

        assert_eq!(run.code, Some(2), "{flags:?}: {run:?}");
    }
}

#[tokio::test]
async fn the_token_never_shows_with_verbose() {
    let server = server_of("0.8.0").await;
    mount_device(&server, 600, 5).await;
    mount_poll_error(&server, "authorization_pending", 1).await;
    mount_poll_token(&server).await;
    let home = tempfile::tempdir().expect("a temp dir");

    let run = device_login(&server, home.path()).args(["--verbose"]).run().await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert!(
        run.stderr.contains("POST"),
        "verbose shows the requests: {}",
        run.stderr
    );
    for output in [&run.stdout, &run.stderr] {
        assert!(!output.contains("device-token-not-real"), "{output}");
        assert!(!output.contains(DEVICE_CODE), "{output}");
    }
}

// ---- the browser ----

/// A fake opener script. It writes its first argument to `<dir>/opened`.
#[cfg(unix)]
fn fake_opener(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("open-browser");
    let marker = dir.join("opened");
    fs::write(
        &script,
        format!("#!/bin/sh\nprintf '%s' \"$1\" > '{}'\n", marker.display()),
    )
    .expect("write the script");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod");
    (script, marker)
}

/// The text of `file`, after a short wait. The CLI does not wait for the opener.
#[cfg(unix)]
fn wait_for(file: &Path) -> Option<String> {
    for _ in 0..100 {
        if let Ok(text) = fs::read_to_string(file)
            && !text.is_empty()
        {
            return Some(text);
        }
        pause(Duration::from_millis(50));
    }
    None
}

/// The flags and the env of one run that must not open a browser.
#[cfg(unix)]
type Skip = (&'static [&'static str], &'static [(&'static str, &'static str)]);

#[cfg(unix)]
#[tokio::test]
async fn the_cli_opens_the_page_only_with_a_display_and_no_skip_rule() {
    let server = server_of("0.8.0").await;
    mount_device(&server, 600, 5).await;
    mount_poll_token(&server).await;
    let complete = format!("{}/device?code={USER_CODE}", server.uri());

    // A display and no skip rule: the CLI opens the page.
    let dir = tempfile::tempdir().expect("a temp dir");
    let (script, marker) = fake_opener(dir.path());
    let run = device_login(&server, dir.path())
        .env("MOTHTRAP_BROWSER", &script.display().to_string())
        .env("DISPLAY", ":99")
        .run()
        .await;
    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(wait_for(&marker).as_deref(), Some(complete.as_str()));

    // Each skip rule: --no-browser, no display, CI and SSH.
    let skips: [Skip; 5] = [
        (&["--no-browser"], &[("DISPLAY", ":99")]),
        (&[], &[]),
        (&[], &[("DISPLAY", ":99"), ("CI", "true")]),
        (
            &[],
            &[("DISPLAY", ":99"), ("SSH_CONNECTION", "10.0.0.1 5000 10.0.0.2 22")],
        ),
        (&[], &[("WAYLAND_DISPLAY", "wayland-1"), ("SSH_TTY", "/dev/pts/3")]),
    ];
    for (flags, env) in skips {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (script, marker) = fake_opener(dir.path());
        let mut cli = device_login(&server, dir.path())
            .env("MOTHTRAP_BROWSER", &script.display().to_string())
            .args(flags.iter().copied());
        for (key, value) in env {
            cli = cli.env(key, value);
        }
        let run = cli.run().await;
        assert_eq!(run.code, Some(0), "{flags:?} {env:?}: {run:?}");
        pause(Duration::from_millis(200));
        assert!(!marker.exists(), "{flags:?} {env:?}: the CLI must not open the page");
        assert_eq!(progress(&run)["data"]["verification_uri_complete"], complete.as_str());
    }
}

// ---- a real terminal ----

/// Runs the binary in a pseudo terminal with `script` (util-linux). `input`
/// goes to the terminal after a short wait. `None` when `script` is not
/// available.
#[cfg(target_os = "linux")]
fn run_in_terminal(args: &[&str], env: &[(&str, &str)], home: &Path, input: &str) -> Option<String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let probe = Command::new("script").arg("--version").output().ok()?;
    if !probe.status.success() {
        return None;
    }
    let mut line = format!("'{}'", env!("CARGO_BIN_EXE_mothtrap"));
    for arg in args {
        line.push_str(" '");
        line.push_str(arg);
        line.push('\'');
    }
    let mut command = Command::new("script");
    command.args(["--quiet", "--return", "--command", &line, "/dev/null"]);
    for key in [
        "MOTHTRAP_URL",
        "MOTHTRAP_TOKEN",
        "MOTHTRAP_PROJECT",
        "MOTHTRAP_OUTPUT",
        "MOTHTRAP_NO_INPUT",
        "MOTHTRAP_BROWSER",
        "CI",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "SSH_CONNECTION",
        "SSH_CLIENT",
        "SSH_TTY",
    ] {
        command.env_remove(key);
    }
    command
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("NO_COLOR", "1");
    for (key, value) in env {
        command.env(key, value);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    // The prompt must exist before the input comes, or the terminal echoes it.
    pause(Duration::from_millis(1500));
    let _ = stdin.write_all(input.as_bytes());
    let output = child.wait_with_output().ok()?;
    drop(stdin);
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn in_a_terminal_the_login_uses_the_device_flow_on_v0_8_0() {
    let server = server_of("0.8.0").await;
    mount_device(&server, 600, 5).await;
    mount_poll_error(&server, "authorization_pending", 1).await;
    mount_poll_token(&server).await;
    let home = tempfile::tempdir().expect("a temp dir");
    let uri = server.uri();
    let home_path = home.path().to_path_buf();

    let found = tokio::task::spawn_blocking(move || {
        run_in_terminal(&["auth", "login", "--url", &uri], &[(FAKE_SLEEP, "1")], &home_path, "")
    })
    .await
    .expect("the run thread");
    let Some(text) = found else {
        eprintln!("skip: the script command is not available");
        return;
    };

    assert!(text.contains(USER_CODE), "{text}");
    assert!(
        text.contains(&format!("{}/device?code={USER_CODE}", server.uri())),
        "{text}"
    );
    assert!(text.contains("The token works on"), "{text}");
    assert!(!text.contains("device-token-not-real"), "{text}");
    let stored = fs::read_to_string(config_file(home.path())).expect("the config file");
    assert!(stored.contains(DEVICE_TOKEN), "the config file holds the token");
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn in_a_terminal_an_older_server_falls_back_to_the_token_prompt() {
    let server = server_of("0.7.0").await;
    let token = "8|prompt-token-not-real-0003";
    Mock::given(method("GET"))
        .and(path("/api/v1/me"))
        .and(bearer_token(token))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Mothtrap-Version", "0.7.0")
                .set_body_json(me_body("0.7.0", 8)),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    let home = tempfile::tempdir().expect("a temp dir");
    let uri = server.uri();
    let home_path = home.path().to_path_buf();

    let found = tokio::task::spawn_blocking(move || {
        run_in_terminal(
            &["auth", "login", "--url", &uri],
            &[],
            &home_path,
            &format!("{token}\n"),
        )
    })
    .await
    .expect("the run thread");
    let Some(text) = found else {
        eprintln!("skip: the script command is not available");
        return;
    };

    assert!(text.contains("/settings/tokens"), "{text}");
    assert!(text.contains("Token:"), "{text}");
    assert!(text.contains("The token works on"), "{text}");
    assert!(
        !text.contains("prompt-token-not-real"),
        "the prompt does not echo: {text}"
    );
    assert!(
        bodies(&server, "/api/v1/auth/device").await.is_empty(),
        "no device request"
    );
}
