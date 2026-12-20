//! The guards: an unknown command, a server command and the server image.

mod support;

use support::Cli;

#[test]
fn an_unknown_command_suggests_the_closest_match() {
    let run = Cli::new().args(["comands"]).run_blocking();

    assert_eq!(run.code, Some(2), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], false);
    assert_eq!(envelope["command"], "client");
    assert_eq!(envelope["schema"], 1);
    let error = &envelope["errors"][0];
    assert_eq!(error["code"], "unknown_command");
    assert!(
        error["message"].as_str().expect("a message").contains("commands"),
        "{error}"
    );
    assert_eq!(error["next"], "mothtrap commands --help");
}

#[test]
fn an_unknown_command_with_no_match_points_to_the_command_list() {
    let run = Cli::new().args(["zzzzzz"]).run_blocking();

    assert_eq!(run.code, Some(2), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "unknown_command");
    assert_eq!(error["next"], "mothtrap commands --json");
}

#[test]
fn an_unknown_flag_is_in_the_envelope_of_its_command() {
    let run = Cli::new().args(["api", "GET", "/projects", "--nope"]).run_blocking();

    assert_eq!(run.code, Some(2), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["command"], "client.api");
    assert_eq!(envelope["errors"][0]["code"], "unknown_flag");
    assert_eq!(envelope["errors"][0]["next"], "mothtrap api --help");
}

#[test]
fn a_colon_command_prints_the_docker_exec_line() {
    let run = Cli::new()
        .args([
            "--json",
            "token:create",
            "--name",
            "ci token",
            "--abilities",
            "issues:read",
        ])
        .run_blocking();

    assert_eq!(run.code, Some(2), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], false);
    assert_eq!(envelope["command"], "client");
    let error = &envelope["errors"][0];
    assert_eq!(error["code"], "server_command");
    assert!(
        error["message"].as_str().expect("a message").contains("token:create"),
        "{error}"
    );
    assert!(
        error["fix"].as_str().is_some_and(|fix| fix.contains("docker exec")),
        "{error}"
    );
    assert_eq!(
        error["next"],
        "docker exec mothtrap mothtrap token:create --name 'ci token' --abilities issues:read"
    );
}

#[test]
fn a_server_command_with_no_colon_prints_the_docker_exec_line() {
    for name in ["install", "setup-url"] {
        let run = Cli::new().args([name]).run_blocking();

        assert_eq!(run.code, Some(2), "{name}: {run:?}");
        let error = &run.json()["errors"][0];
        assert_eq!(error["code"], "server_command", "{name}");
        assert_eq!(error["next"], format!("docker exec mothtrap mothtrap {name}"));
    }
}

#[test]
fn the_docker_exec_line_uses_the_container_name_of_compose() {
    let run = Cli::new()
        .env("MOTHTRAP_CONTAINER", "errors")
        .args(["mcp:connect", "claude"])
        .run_blocking();

    assert_eq!(run.code, Some(2), "{run:?}");
    assert_eq!(
        run.json()["errors"][0]["next"],
        "docker exec errors mothtrap mcp:connect claude"
    );
}

#[test]
fn the_client_stops_in_the_server_image() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let marker = dir.path().join("env.sh");
    std::fs::write(&marker, "").expect("write the marker");

    let run = Cli::new()
        .env("MOTHTRAP_CLI_IMAGE_MARKER", marker.to_str().expect("UTF-8"))
        .args(["commands"])
        .run_blocking();

    assert_eq!(run.code, Some(2), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["command"], "client.commands");
    let error = &envelope["errors"][0];
    assert_eq!(error["code"], "in_server_image");
    assert!(
        error["message"].as_str().expect("a message").contains("server image"),
        "{error}"
    );
}

#[test]
fn the_client_runs_when_the_marker_is_missing() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let marker = dir.path().join("env.sh");

    let run = Cli::new()
        .env("MOTHTRAP_CLI_IMAGE_MARKER", marker.to_str().expect("UTF-8"))
        .args(["commands"])
        .run_blocking();

    assert_eq!(run.code, Some(0), "{run:?}");
}

#[test]
fn the_guard_does_not_catch_the_client_doctor_command() {
    let run = Cli::new().args(["doctor"]).run_blocking();

    let envelope = run.json();
    assert_eq!(envelope["command"], "client.doctor", "{run:?}");
    assert_ne!(envelope["errors"][0]["code"], "server_command", "{run:?}");
    assert_eq!(run.code, Some(10), "no URL: {run:?}");
}

#[test]
fn doctor_fix_is_a_server_command() {
    let run = Cli::new().args(["doctor", "--fix"]).run_blocking();

    assert_eq!(run.code, Some(2), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "server_command");
    assert_eq!(error["next"], "docker exec mothtrap mothtrap doctor --fix");
}
