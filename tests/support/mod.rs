//! Helpers that run the real `mothtrap` binary with a clean environment.

#![allow(dead_code, reason = "Each test binary uses a different part of the helpers.")]

use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;
use tempfile::TempDir;

/// A token value for the tests. It is not a real token.
pub const TOKEN: &str = "7|test-token-not-real-0001";

/// The path of the user config file under a home folder.
pub fn config_file(home: &Path) -> PathBuf {
    home.join(".config").join("mothtrap").join("config.toml")
}

/// The variables that change the behavior of the binary. Each run removes them,
/// so the environment of the developer or of CI has no effect.
const CLEARED: &[&str] = &[
    "MOTHTRAP_URL",
    "MOTHTRAP_TOKEN",
    "MOTHTRAP_PROJECT",
    "MOTHTRAP_OUTPUT",
    "MOTHTRAP_NO_INPUT",
    "MOTHTRAP_CONTAINER",
    "MOTHTRAP_CLI_IMAGE_MARKER",
    "MOTHTRAP_CLI_TEST_GROUP_BYTES",
    "MOTHTRAP_CLI_TEST_FAKE_SLEEP",
    "MOTHTRAP_BROWSER",
    // The browser rule of the device login reads them.
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "SSH_CONNECTION",
    "SSH_CLIENT",
    "SSH_TTY",
    "CI",
    "NO_COLOR",
    "CLICOLOR_FORCE",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
    // The commit and the repository of `deploys new`. CI sets some of them.
    "GITHUB_SHA",
    "GITHUB_REPOSITORY",
    "CI_COMMIT_SHA",
    "CI_PROJECT_PATH",
    "BITBUCKET_COMMIT",
    "BITBUCKET_REPO_FULL_NAME",
    "CIRCLE_SHA1",
    "CIRCLE_PROJECT_USERNAME",
    "CIRCLE_PROJECT_REPONAME",
    // The default release of `sourcemaps upload`.
    "MOTHTRAP_RELEASE",
    "VITE_MOTHTRAP_RELEASE",
    "NEXT_PUBLIC_MOTHTRAP_RELEASE",
    "GIT_DIR",
    "GIT_WORK_TREE",
];

/// One run of the binary.
pub struct Cli {
    args: Vec<String>,
    env: Vec<(String, String)>,
    stdin: Option<String>,
    home: TempDir,
    /// A home folder that two or more runs share. It replaces `home`.
    shared_home: Option<PathBuf>,
    cwd: Option<PathBuf>,
}

/// The result of one run.
#[derive(Debug)]
pub struct Run {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Run {
    /// Parses stdout as one JSON document.
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.stdout).unwrap_or_else(|error| {
            panic!(
                "stdout is not JSON ({error}): {:?}\nstderr: {}",
                self.stdout, self.stderr
            )
        })
    }
}

impl Cli {
    pub fn new() -> Self {
        Self {
            args: Vec::new(),
            env: Vec::new(),
            stdin: None,
            home: TempDir::new().expect("a temp dir"),
            shared_home: None,
            cwd: None,
        }
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn env(mut self, key: &str, value: &str) -> Self {
        self.env.push((key.to_owned(), value.to_owned()));
        self
    }

    /// Sets `MOTHTRAP_URL` and `MOTHTRAP_TOKEN` for the fake server.
    pub fn server(self, uri: &str) -> Self {
        self.env("MOTHTRAP_URL", uri).env("MOTHTRAP_TOKEN", TOKEN)
    }

    pub fn stdin(mut self, text: &str) -> Self {
        self.stdin = Some(text.to_owned());
        self
    }

    pub fn cwd(mut self, dir: &Path) -> Self {
        self.cwd = Some(dir.to_path_buf());
        self
    }

    /// Uses `dir` as the home folder, so two or more runs share the user
    /// config file.
    pub fn home_at(mut self, dir: &Path) -> Self {
        self.shared_home = Some(dir.to_path_buf());
        self
    }

    /// The home folder of this run. The user config file is in
    /// `<home>/.config/mothtrap/config.toml`.
    pub fn home(&self) -> &Path {
        self.shared_home.as_deref().unwrap_or_else(|| self.home.path())
    }

    /// Runs the binary on a blocking thread, so the fake server keeps serving.
    pub async fn run(self) -> Run {
        tokio::task::spawn_blocking(move || self.run_blocking())
            .await
            .expect("the run thread")
    }

    /// Starts the binary with stdout and stderr on pipes, and does not wait.
    /// stdin is empty. The e2e test of the device login reads stderr while
    /// the binary runs. Use [`Cli::home_at`], so the home folder stays.
    pub fn spawn(self) -> std::process::Child {
        let mut command = self.command();
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the binary starts")
    }

    /// The command of the binary with the clean environment.
    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mothtrap"));
        command.args(&self.args);
        for key in CLEARED {
            command.env_remove(key);
        }
        let home = self.home().to_path_buf();
        let config_home = home.join(".config");
        command
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", &config_home)
            .env("APPDATA", &config_home)
            .env("USERPROFILE", &home);
        for (key, value) in &self.env {
            command.env(key, value);
        }
        command.current_dir(self.cwd.as_deref().unwrap_or(&home));
        command
    }

    pub fn run_blocking(self) -> Run {
        let mut command = self.command();
        command
            .stdin(if self.stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = command.spawn().expect("the binary starts");
        if let Some(text) = &self.stdin {
            let mut stdin = child.stdin.take().expect("a stdin pipe");
            // A binary that stops with a usage error does not read stdin.
            match stdin.write_all(text.as_bytes()) {
                Err(error) if error.kind() == ErrorKind::BrokenPipe => {}
                result => result.expect("write stdin"),
            }
        }
        let output = child.wait_with_output().expect("the binary ends");

        Run {
            code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }
}

/// Mounts `GET /api/v1/me` with the `Mothtrap-Version` header `version`.
/// `organizations` are the `(id, slug)` pairs of the user. The commands read
/// the server version from this answer before they send a slug or a short id.
pub async fn mount_me(server: &wiremock::MockServer, version: &str, organizations: &[(u64, &str)]) {
    let organizations: Vec<Value> = organizations
        .iter()
        .map(|(id, slug)| serde_json::json!({"id": id, "name": slug.to_uppercase(), "slug": slug, "role": "owner"}))
        .collect();
    let body = serde_json::json!({"data": {
        "user": {"id": 7, "name": "QA", "email": "qa@example.com"},
        "organizations": organizations,
        "token": {"id": 1, "name": "agent", "abilities": ["projects:read", "issues:read", "issues:write"], "expires_at": null, "last_used_at": null},
        "server": {"version": version, "protocol": "1.2"},
    }});
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path("/api/v1/me"))
        .respond_with(
            wiremock::ResponseTemplate::new(200)
                .insert_header("Mothtrap-Version", version)
                .set_body_json(body),
        )
        .mount(server)
        .await;
}

/// The paths of the requests that the fake server received, in order.
pub async fn request_paths(server: &wiremock::MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .map(|request| request.url.path().to_owned())
        .collect()
}
