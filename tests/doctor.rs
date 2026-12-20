//! `mothtrap doctor` against a fake Mothtrap server. Each check gives ok,
//! warn, fail or skip.

mod support;

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use wiremock::matchers::{bearer_token, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use support::{Cli, TOKEN, config_file};

const ALL_ABILITIES: [&str; 6] = [
    "projects:read",
    "projects:write",
    "issues:read",
    "issues:write",
    "releases:read",
    "releases:write",
];

fn me_body(abilities: &[&str], expires_at: Option<&str>) -> Value {
    json!({"data": {
        "user": {"id": 7, "name": "Ana QA", "email": "ana@example.com"},
        "organizations": [{"id": 1, "name": "Acme", "slug": "acme", "role": "owner"}],
        "token": {"id": 7, "name": "laptop", "abilities": abilities, "expires_at": expires_at, "last_used_at": null},
        "server": {"version": "0.7.0", "protocol": "1.2"},
    }})
}

/// A time in seconds since 1970 as `YYYY-MM-DDTHH:MM:SSZ`, with the
/// `civil_from_days` algorithm of Howard Hinnant.
fn utc_text(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

fn days_from_now(days: u64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("a clock").as_secs();
    utc_text(now + days * 86_400)
}

async fn mount_health(server: &MockServer, status: u16) {
    let body = if status == 200 { "ok" } else { "fail" };
    Mock::given(method("GET"))
        .and(path("/healthz"))
        .respond_with(ResponseTemplate::new(status).set_body_json(json!({"status": body})))
        .mount(server)
        .await;
}

async fn mount_me(server: &MockServer, template: ResponseTemplate) {
    Mock::given(method("GET"))
        .and(path("/api/v1/me"))
        .and(bearer_token(TOKEN))
        .respond_with(template)
        .mount(server)
        .await;
}

fn me_ok(abilities: &[&str], expires_at: Option<&str>) -> ResponseTemplate {
    ResponseTemplate::new(200)
        .insert_header("Mothtrap-Version", "0.7.0")
        .set_body_json(me_body(abilities, expires_at))
}

async fn mount_project(server: &MockServer, id: u64) {
    Mock::given(method("GET"))
        .and(path(format!("/api/v1/projects/{id}")))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Mothtrap-Version", "0.7.0")
                .set_body_json(json!({"data": {"id": id, "slug": "shop", "name": "Shop"}})),
        )
        .mount(server)
        .await;
}

/// The check with `name` in the data of the doctor.
fn check<'a>(data: &'a Value, name: &str) -> &'a Value {
    data["checks"]
        .as_array()
        .expect("a list of checks")
        .iter()
        .find(|check| check["name"] == name)
        .unwrap_or_else(|| panic!("no check {name} in {data}"))
}

fn status_of(data: &Value, name: &str) -> String {
    check(data, name)["status"].as_str().expect("a status").to_owned()
}

#[tokio::test]
async fn every_check_passes_on_a_healthy_server() {
    let server = MockServer::start().await;
    mount_health(&server, 200).await;
    mount_me(&server, me_ok(&ALL_ABILITIES, Some(&days_from_now(60)))).await;
    mount_project(&server, 3).await;

    let run = Cli::new()
        .server(&server.uri())
        .env("MOTHTRAP_PROJECT", "3")
        .args(["doctor"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], true);
    assert_eq!(envelope["command"], "client.doctor");
    let data = &envelope["data"];
    let names: Vec<&str> = data["checks"]
        .as_array()
        .expect("checks")
        .iter()
        .filter_map(|check| check["name"].as_str())
        .collect();
    assert_eq!(
        names,
        [
            "config_file",
            "url",
            "reachable",
            "token",
            "server_version",
            "token_expiry",
            "abilities",
            "project",
            "clock",
            "git",
            "skills"
        ]
    );
    for name in [
        "url",
        "reachable",
        "token",
        "server_version",
        "token_expiry",
        "abilities",
        "project",
        "clock",
    ] {
        assert_eq!(status_of(data, name), "ok", "{name}: {}", check(data, name));
        assert_eq!(check(data, name)["ok"], true, "{name}");
    }
    // No user config file, and the temp folder is not a git repository.
    assert_eq!(status_of(data, "config_file"), "skip");
    assert_eq!(status_of(data, "git"), "skip");
    let skills = check(data, "skills");
    assert_eq!(skills["status"], "warn");
    assert!(
        skills["message"]
            .as_str()
            .is_some_and(|text| text.contains("not installed")),
        "{skills}"
    );
    assert_eq!(skills["fix"], "Run mothtrap skills install.");
    for item in data["checks"].as_array().expect("checks") {
        assert!(item["message"].is_string(), "{item}");
        assert!(item.get("fix").is_some(), "{item}");
    }
    assert_eq!(data["summary"]["fail"], 0);
}

#[tokio::test]
async fn warnings_keep_exit_0() {
    let server = MockServer::start().await;
    mount_health(&server, 200).await;
    mount_me(
        &server,
        me_ok(&["releases:write"], Some(&days_from_now(3))).insert_header("Date", "Sat, 01 Jan 2000 00:00:00 GMT"),
    )
    .await;

    let run = Cli::new().server(&server.uri()).args(["doctor"]).run().await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], true);
    let data = &envelope["data"];
    assert_eq!(
        status_of(data, "token_expiry"),
        "warn",
        "{}",
        check(data, "token_expiry")
    );
    let abilities = check(data, "abilities");
    assert_eq!(abilities["status"], "warn");
    assert!(
        abilities["message"]
            .as_str()
            .is_some_and(|text| text.contains("issues:read")),
        "{abilities}"
    );
    assert_eq!(status_of(data, "project"), "warn");
    assert_eq!(status_of(data, "clock"), "warn", "{}", check(data, "clock"));
    assert!(check(data, "clock")["fix"].is_string());
}

#[tokio::test]
async fn a_rejected_token_fails_with_exit_11() {
    let server = MockServer::start().await;
    mount_health(&server, 200).await;
    mount_me(
        &server,
        ResponseTemplate::new(401)
            .insert_header("Mothtrap-Version", "0.7.0")
            .set_body_json(json!({"message": "Unauthenticated."})),
    )
    .await;

    let run = Cli::new()
        .server(&server.uri())
        .env("MOTHTRAP_PROJECT", "3")
        .args(["doctor"])
        .run()
        .await;

    assert_eq!(run.code, Some(11), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], false);
    assert_eq!(envelope["errors"][0]["code"], "token_rejected");
    let data = &envelope["data"];
    assert_eq!(status_of(data, "token"), "fail");
    assert_eq!(check(data, "token")["ok"], false);
    assert_eq!(status_of(data, "server_version"), "ok");
    for name in ["token_expiry", "abilities", "project"] {
        assert_eq!(status_of(data, name), "skip", "{name}");
    }
}

#[tokio::test]
async fn a_server_older_than_v0_7_0_fails_with_exit_33() {
    let server = MockServer::start().await;
    mount_health(&server, 200).await;
    Mock::given(method("GET"))
        .and(path("/api/v1/me"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects"))
        .and(query_param("per_page", "1"))
        .and(bearer_token(TOKEN))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [], "meta": {"next_cursor": null}})))
        .mount(&server)
        .await;

    let run = Cli::new().server(&server.uri()).args(["doctor"]).run().await;

    assert_eq!(run.code, Some(33), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["errors"][0]["code"], "server_too_old");
    let data = &envelope["data"];
    assert_eq!(status_of(data, "token"), "warn", "{}", check(data, "token"));
    let version = check(data, "server_version");
    assert_eq!(version["status"], "fail");
    assert!(
        version["message"].as_str().is_some_and(|text| text.contains("v0.7.0")),
        "{version}"
    );
    assert_eq!(status_of(data, "token_expiry"), "skip");
    assert_eq!(status_of(data, "abilities"), "skip");
}

#[tokio::test]
async fn no_url_fails_with_exit_10_and_skips_the_server_checks() {
    let run = Cli::new().args(["doctor"]).run().await;

    assert_eq!(run.code, Some(10), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["errors"][0]["code"], "no_url");
    let data = &envelope["data"];
    assert_eq!(status_of(data, "url"), "fail");
    for name in [
        "reachable",
        "token",
        "server_version",
        "token_expiry",
        "abilities",
        "project",
        "clock",
    ] {
        assert_eq!(status_of(data, name), "skip", "{name}");
    }
}

#[tokio::test]
async fn no_token_fails_with_exit_10_and_still_reads_the_server_version() {
    let server = MockServer::start().await;
    mount_health(&server, 200).await;
    Mock::given(method("GET"))
        .and(path("/api/v1/me"))
        .respond_with(
            ResponseTemplate::new(401)
                .insert_header("Mothtrap-Version", "0.7.1")
                .set_body_json(json!({"message": "Unauthenticated."})),
        )
        .mount(&server)
        .await;

    let run = Cli::new()
        .env("MOTHTRAP_URL", &server.uri())
        .args(["doctor"])
        .run()
        .await;

    assert_eq!(run.code, Some(10), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["errors"][0]["code"], "no_token");
    assert_eq!(envelope["errors"][0]["next"], "mothtrap auth login");
    let data = &envelope["data"];
    assert_eq!(status_of(data, "token"), "fail");
    assert_eq!(
        status_of(data, "server_version"),
        "ok",
        "{}",
        check(data, "server_version")
    );
}

#[tokio::test]
async fn an_unhealthy_server_fails_with_exit_30() {
    let server = MockServer::start().await;
    mount_health(&server, 503).await;
    mount_me(&server, me_ok(&ALL_ABILITIES, None)).await;

    let run = Cli::new().server(&server.uri()).args(["doctor"]).run().await;

    assert_eq!(run.code, Some(30), "{run:?}");
    let data = &run.json()["data"];
    assert_eq!(status_of(data, "reachable"), "fail");
    assert_eq!(status_of(data, "token"), "ok");
    assert_eq!(status_of(data, "token_expiry"), "ok");
}

#[tokio::test]
async fn a_server_that_does_not_answer_fails_with_exit_31() {
    // Port 1 on the loopback address has no listener.
    let run = Cli::new().server("http://127.0.0.1:1").args(["doctor"]).run().await;

    assert_eq!(run.code, Some(31), "{run:?}");
    let data = &run.json()["data"];
    assert_eq!(status_of(data, "reachable"), "fail");
    for name in [
        "token",
        "server_version",
        "token_expiry",
        "abilities",
        "project",
        "clock",
    ] {
        assert_eq!(status_of(data, name), "skip", "{name}");
    }
}

#[tokio::test]
async fn a_missing_default_project_fails_with_exit_1() {
    let server = MockServer::start().await;
    mount_health(&server, 200).await;
    mount_me(&server, me_ok(&ALL_ABILITIES, None)).await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects/99"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({"message": "Not Found"})))
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .env("MOTHTRAP_PROJECT", "99")
        .args(["doctor"])
        .run()
        .await;

    assert_eq!(run.code, Some(1), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["errors"][0]["code"], "project_not_found");
    assert_eq!(status_of(&envelope["data"], "project"), "fail");
}

#[cfg(unix)]
#[tokio::test]
async fn a_config_file_that_others_can_read_fails_with_exit_1() {
    use std::os::unix::fs::PermissionsExt;

    let server = MockServer::start().await;
    mount_health(&server, 200).await;
    mount_me(&server, me_ok(&ALL_ABILITIES, None)).await;
    let home = tempfile::tempdir().expect("a temp dir");
    let file = config_file(home.path());
    std::fs::create_dir_all(file.parent().expect("a parent")).expect("the config dir");
    std::fs::write(&file, format!("url = \"{}\"\ntoken = \"{TOKEN}\"\n", server.uri())).expect("write");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).expect("chmod");

    let run = Cli::new().home_at(home.path()).args(["doctor"]).run().await;

    assert_eq!(run.code, Some(1), "{run:?}");
    let envelope = run.json();
    let config = check(&envelope["data"], "config_file");
    assert_eq!(config["status"], "fail");
    assert!(
        config["fix"].as_str().is_some_and(|fix| fix.contains("chmod 600")),
        "{config}"
    );
    assert_eq!(status_of(&envelope["data"], "token"), "ok");
    assert!(!run.stdout.contains("not-real"), "{}", run.stdout);
}

#[tokio::test]
async fn the_token_never_shows_with_verbose() {
    let server = MockServer::start().await;
    mount_health(&server, 200).await;
    mount_me(&server, me_ok(&ALL_ABILITIES, None)).await;

    let run = Cli::new()
        .server(&server.uri())
        .args(["doctor", "--verbose"])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert!(run.stderr.contains("GET"), "{}", run.stderr);
    assert!(!run.stderr.contains("not-real"), "{}", run.stderr);
    assert!(!run.stdout.contains("not-real"), "{}", run.stdout);
}

// ---- the skills check ----

/// The skills check of a doctor run with no URL. The other checks fail or
/// skip, but the skills check runs on this computer only.
fn skills_check(home: &std::path::Path, project: &std::path::Path) -> Value {
    let run = Cli::new().home_at(home).cwd(project).args(["doctor"]).run_blocking();
    check(&run.json()["data"], "skills").clone()
}

fn temp_project() -> tempfile::TempDir {
    let project = tempfile::tempdir().expect("a temp project");
    std::fs::create_dir(project.path().join(".git")).expect("a .git folder");
    project
}

#[test]
fn the_skills_check_passes_when_the_skills_are_current() {
    let home = tempfile::tempdir().expect("a temp home");
    let project = temp_project();
    let install = Cli::new()
        .home_at(home.path())
        .cwd(project.path())
        .args(["skills", "install", "--global", "--agent", "claude"])
        .run_blocking();
    assert_eq!(install.code, Some(0), "{install:?}");

    let skills = skills_check(home.path(), project.path());

    assert_eq!(skills["status"], "ok", "{skills}");
    let dir = home.path().join(".claude").join("skills");
    assert!(
        skills["message"]
            .as_str()
            .is_some_and(|text| text.contains(&*dir.to_string_lossy())),
        "{skills}"
    );
}

#[test]
fn the_skills_check_warns_when_the_skills_are_outdated() {
    let home = tempfile::tempdir().expect("a temp home");
    let project = temp_project();
    let install = Cli::new()
        .home_at(home.path())
        .cwd(project.path())
        .args(["skills", "install", "--agent", "claude"])
        .run_blocking();
    assert_eq!(install.code, Some(0), "{install:?}");
    let file = project.path().join(".claude/skills/mothtrap/SKILL.md");
    let text = std::fs::read_to_string(&file).expect("the skill file");
    let marker = text.rfind("<!-- mothtrap-cli-version:").expect("a marker");
    let old = mothtrap_cli::skills::stamp(&format!("{}Older text.\n", &text[..marker]), "0.0.1");
    std::fs::write(&file, old).expect("the old file");

    let skills = skills_check(home.path(), project.path());

    assert_eq!(skills["status"], "warn", "{skills}");
    assert!(
        skills["message"].as_str().is_some_and(|text| text.contains("outdated")),
        "{skills}"
    );
    assert_eq!(skills["fix"], "Run mothtrap skills install --agent claude.");
}
