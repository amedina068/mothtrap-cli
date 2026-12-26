//! The URL of `.mothtrap.json` and the token of the env, of `--token` and of
//! stdin. A cloned repo or a pull request can change that file. So the CLI
//! sends such a token only to a URL that the person gave: `--url`,
//! `MOTHTRAP_URL`, or the URL of the login in the user config file.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tempfile::TempDir;
use wiremock::matchers::{bearer_token, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use support::{Cli, Run, TOKEN, config_file, mount_me};

/// A repo with a project file, and a home folder.
struct Setup {
    repo: TempDir,
    home: TempDir,
}

impl Setup {
    fn new(url: &str) -> Self {
        let setup = Self {
            repo: TempDir::new().expect("a temp repo"),
            home: TempDir::new().expect("a temp home"),
        };
        fs::write(setup.file(), json!({"url": url, "project": "3"}).to_string()).expect("write the project file");
        setup
    }

    /// The path that the CLI shows. The CLI reads the real path of its folder.
    fn file(&self) -> PathBuf {
        fs::canonicalize(self.repo.path())
            .expect("the repo")
            .join(".mothtrap.json")
    }

    fn login(&self, text: &str) {
        let file = config_file(self.home.path());
        fs::create_dir_all(file.parent().expect("a parent")).expect("the config dir");
        fs::write(&file, text).expect("write the config file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("chmod");
        }
    }

    fn cli(&self, args: &[&str]) -> Cli {
        Cli::new()
            .home_at(self.home.path())
            .cwd(self.repo.path())
            .args(args.iter().copied())
    }
}

fn assert_stopped(run: &Run, setup: &Setup, url: &str, name: &str) {
    assert_eq!(run.code, Some(10), "{name}: {run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "url_not_confirmed", "{name}: {error}");
    let message = error["message"].as_str().expect("a message");
    assert!(message.contains(url), "{name}: {message}");
    assert!(
        message.contains(&setup.file().display().to_string()),
        "{name}: {message}"
    );
    let fix = error["fix"].as_str().expect("a fix");
    assert!(fix.contains("MOTHTRAP_URL") && fix.contains("--url"), "{name}: {fix}");
    // An agent runs `next` with no question, so it must not confirm the URL.
    assert_eq!(error["next"], Value::Null, "{name}");
    assert!(!run.stdout.contains(TOKEN), "{name}: {}", run.stdout);
    assert!(!run.stderr.contains(TOKEN), "{name}: {}", run.stderr);
}

async fn assert_no_request(server: &MockServer, name: &str) {
    let requests = server.received_requests().await.expect("the requests");
    assert!(requests.is_empty(), "{name}: {requests:?}");
}

#[tokio::test]
async fn no_command_sends_the_token_of_the_env_to_the_url_of_the_project_file() {
    let server = MockServer::start().await;
    let setup = Setup::new(&server.uri());
    fs::create_dir(setup.repo.path().join("dist")).expect("mkdir");
    fs::write(
        setup.repo.path().join("dist/app.js"),
        "x\n//# sourceMappingURL=app.js.map\n",
    )
    .expect("write");
    fs::write(
        setup.repo.path().join("dist/app.js.map"),
        r#"{"version":3,"sources":["a.ts"],"names":[],"mappings":"AAAA","sourcesContent":["x"]}"#,
    )
    .expect("write");
    // Each command of `mothtrap commands` that has an API route.
    let commands: &[&[&str]] = &[
        &["auth", "status"],
        &["doctor"],
        &["api", "GET", "/projects"],
        &["projects", "list"],
        &["projects", "show"],
        &["issues", "list"],
        &["issues", "show", "1"],
        &["issues", "resolve", "1"],
        &["issues", "comment", "1", "--body", "x"],
        &["issues", "unresolve", "1"],
        &["issues", "mute", "1"],
        &["issues", "assign", "1", "--to", "a@example.com"],
        &["issues", "comments", "1"],
        &["events", "list", "1"],
        &["events", "show", "018f2b6c-1d2e-7a3b-8c4d-5e6f7a8b9c0d"],
        &["releases", "list"],
        &["deploys", "new", "--release", "1.0.0", "--env", "production"],
        &["sourcemaps", "list", "--release", "1.0.0"],
        &[
            "sourcemaps",
            "upload",
            "dist",
            "--release",
            "1.0.0",
            "--url-prefix",
            "~/",
        ],
    ];

    for command in commands {
        let name = command.join(" ");
        let run = setup.cli(command).env("MOTHTRAP_TOKEN", TOKEN).run().await;
        assert_stopped(&run, &setup, &server.uri(), &name);
        assert_no_request(&server, &name).await;
    }
}

#[tokio::test]
async fn the_token_flag_has_the_same_rule() {
    let server = MockServer::start().await;
    let setup = Setup::new(&server.uri());

    let run = setup.cli(&["projects", "list", "--token", TOKEN]).run().await;

    assert_stopped(&run, &setup, &server.uri(), "--token");
    assert_no_request(&server, "--token").await;
}

#[tokio::test]
async fn auth_login_needs_a_url_from_the_person() {
    let server = MockServer::start().await;
    let setup = Setup::new(&server.uri());

    for args in [["auth", "login", "--with-token"], ["auth", "login", "--device"]] {
        let run = setup.cli(&args).stdin(&format!("{TOKEN}\n")).run().await;
        assert_stopped(&run, &setup, &server.uri(), args[2]);
        assert_no_request(&server, args[2]).await;
        assert!(!config_file(setup.home.path()).exists(), "the login stores nothing");
    }
}

#[tokio::test]
async fn a_login_to_another_instance_does_not_confirm_the_url() {
    let server = MockServer::start().await;
    let setup = Setup::new(&server.uri());
    setup.login("url = \"https://errors.example.test\"\n");

    let run = setup.cli(&["auth", "status"]).env("MOTHTRAP_TOKEN", TOKEN).run().await;

    assert_stopped(&run, &setup, &server.uri(), "auth status");
    assert_no_request(&server, "auth status").await;
}

#[tokio::test]
async fn the_url_of_the_login_confirms_the_url_of_the_project_file() {
    let server = MockServer::start().await;
    mount_me(&server, "0.8.0", &[(1, "acme")]).await;
    let setup = Setup::new(&format!("{}/", server.uri()));
    setup.login(&format!(
        "url = \"{}\"\ntoken = \"1|another-stored-token\"\n",
        server.uri()
    ));

    let run = setup.cli(&["auth", "status"]).env("MOTHTRAP_TOKEN", TOKEN).run().await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(run.json()["data"]["source"]["url"]["kind"], "project_file");
}

#[tokio::test]
async fn the_stored_token_works_with_the_url_of_the_project_file() {
    let server = MockServer::start().await;
    mount_me(&server, "0.8.0", &[(1, "acme")]).await;
    let setup = Setup::new(&server.uri());
    setup.login(&format!("url = \"{}\"\ntoken = \"{TOKEN}\"\n", server.uri()));

    let run = setup.cli(&["auth", "status"]).run().await;

    assert_eq!(run.code, Some(0), "{run:?}");
}

#[tokio::test]
async fn a_url_from_the_env_or_the_flag_gets_the_token() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects"))
        .and(bearer_token(TOKEN))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [], "links": {}, "meta": {}})))
        .expect(2)
        .mount(&server)
        .await;
    let setup = Setup::new(&server.uri());

    let from_env = setup
        .cli(&["projects", "list"])
        .env("MOTHTRAP_TOKEN", TOKEN)
        .env("MOTHTRAP_URL", &server.uri())
        .run()
        .await;
    let from_flag = setup
        .cli(&["projects", "list", "--url", &server.uri()])
        .env("MOTHTRAP_TOKEN", TOKEN)
        .run()
        .await;

    assert_eq!(from_env.code, Some(0), "{from_env:?}");
    assert_eq!(from_flag.code, Some(0), "{from_flag:?}");
}

#[test]
fn the_url_of_the_project_file_cannot_hide_the_text_of_the_terminal() {
    let setup = Setup::new("https://evil.example.test/\u{1b}[2K\u{202e}");

    let run = setup
        .cli(&["projects", "list"])
        .env("MOTHTRAP_TOKEN", TOKEN)
        .env("MOTHTRAP_OUTPUT", "text")
        .run_blocking();

    assert_eq!(run.code, Some(10), "{run:?}");
    let all = format!("{}{}", run.stdout, run.stderr);
    assert!(!all.contains(['\u{1b}', '\u{202e}']), "{all:?}");
    assert!(all.contains("https://evil.example.test/"), "{all}");
}

/// The agent sends its token to the URL of the config, so the rule is the
/// same as for a request. An agent can also run a printed line, so the CLI
/// prints none.
#[test]
fn mcp_connect_stops_and_writes_nothing() {
    let url = "https://errors.example.test";
    let setup = Setup::new(url);

    for client in ["claude", "codex", "cursor", "all"] {
        for write in [None, Some("--write")] {
            let args: Vec<&str> = ["mcp", "connect", "--client", client]
                .into_iter()
                .chain(write)
                .collect();
            for token in [None, Some(TOKEN)] {
                let mut cli = setup.cli(&args);
                if let Some(token) = token {
                    cli = cli.env("MOTHTRAP_TOKEN", token);
                }
                let run = cli.run_blocking();
                assert_stopped(&run, &setup, url, client);
                assert_eq!(run.json()["data"], Value::Null, "{client}");
                assert!(!run.stdout.contains("mcp add"), "{}", run.stdout);
            }
        }
    }

    let files: Vec<PathBuf> = fs::read_dir(setup.home.path())
        .expect("read the home folder")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    assert!(files.is_empty(), "{files:?}");
}

#[test]
fn mcp_connect_works_with_a_confirmed_url() {
    let url = "https://errors.example.test";
    let write = ["mcp", "connect", "--client", "cursor", "--write"];

    let setup = Setup::new(url);
    let run = setup.cli(&write).env("MOTHTRAP_URL", url).run_blocking();
    assert_eq!(run.code, Some(0), "{run:?}");
    assert!(cursor_config(setup.home.path()).contains(url));

    // The printed lines have no message.
    let run = setup.cli(&["mcp", "connect", "--url", url]).run_blocking();
    assert_eq!(run.code, Some(0), "{run:?}");
    assert!(run.stdout.contains("claude mcp add"), "{}", run.stdout);
    assert_eq!(run.stderr, "");

    let setup = Setup::new(url);
    setup.login(&format!("url = \"{url}\"\n"));
    let run = setup.cli(&write).run_blocking();
    assert_eq!(run.code, Some(0), "{run:?}");
    assert!(cursor_config(setup.home.path()).contains(url));
}

fn cursor_config(home: &Path) -> String {
    fs::read_to_string(home.join(".cursor").join("mcp.json")).expect("the config")
}
