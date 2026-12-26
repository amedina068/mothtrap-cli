//! The device login of `mothtrap auth login` (server slice S10, server
//! v0.8.0). It follows the OAuth 2.0 device authorization grant (RFC 8628).
//!
//! 1. `POST /api/v1/auth/device` with no token gives a device code, a user
//!    code and the approval page.
//! 2. The CLI shows the user code and the page on stderr, and opens the page
//!    in a browser when a person can see one (see [`super::browser`]).
//! 3. The CLI polls `POST /api/v1/auth/token` each `interval` seconds. After
//!    `slow_down`, it adds 5 seconds to the interval and keeps the new value.
//!    It stops at `expires_in`.
//! 4. The first poll after the approval gives the token one time. The caller
//!    checks it with `GET /api/v1/me` and stores it.
//!
//! The device code and the token are [`Secret`] values. No output shows them.

use std::time::{Duration, Instant};

use reqwest::{Method, Url};
use serde_json::{Value, json};

use super::browser;
use crate::client::Client;
use crate::commands::me::{self, Feature};
use crate::config::Secret;
use crate::error::{Error, Kind};
use crate::output::Output;

/// The route that starts a device login.
pub const DEVICE_PATH: &str = "/auth/device";

/// The route that the CLI polls.
pub const TOKEN_PATH: &str = "/auth/token";

/// The grant type of RFC 8628.
pub const GRANT_TYPE: &str = "urn:ietf:params:oauth:grant-type:device_code";

/// With the value `1`, the poll waits count time but do not wait. Only the
/// tests set it, so they do not wait real seconds.
pub const FAKE_SLEEP_ENV: &str = "MOTHTRAP_CLI_TEST_FAKE_SLEEP";

/// The seconds that `slow_down` adds to the interval (RFC 8628 section 3.5).
const SLOW_DOWN_STEP: Duration = Duration::from_secs(5);

/// The envelope name of the progress line.
const COMMAND: &str = "client.auth.login";

/// What the device login sends and shows.
#[derive(Debug, Clone)]
pub struct DeviceLogin {
    /// `client_name`: the name of the new token.
    pub client_name: String,
    /// `abilities`, or `None` for the default of the server.
    pub abilities: Option<Vec<String>>,
    /// `--no-browser`.
    pub no_browser: bool,
    /// The command that starts a new login, for `next`.
    pub rerun: String,
    /// The URL of the token page, for a server with no device login.
    pub token_page: String,
}

/// The answer of `POST /api/v1/auth/device`.
#[derive(Debug)]
struct DeviceAnswer {
    device_code: Secret,
    user_code: String,
    verification_uri: Url,
    verification_uri_complete: Url,
    expires_in: u64,
    interval: u64,
}

/// Runs the device login and returns the new token. `client` has no token.
pub async fn run(client: &Client, login: &DeviceLogin, output: &Output) -> Result<Secret, Error> {
    if !me::server_supports(client, Feature::DeviceLogin).await? {
        return Err(no_device_login(client.server_version(), &login.token_page));
    }
    let code = start(client, login).await?;
    show(&code, login, output);
    poll(client, &code, login, output, &mut Pacer::from_env()).await
}

/// True when the server of `client` has the device login. `client` has no
/// token.
pub async fn available(client: &Client) -> Result<bool, Error> {
    me::server_supports(client, Feature::DeviceLogin).await
}

/// The error of a server with no device login (exit 33).
fn no_device_login(version: Option<&str>, page: &str) -> Error {
    me::feature_too_old(
        "The device login (auth login --device)",
        Feature::DeviceLogin,
        version,
        &format!(
            "Create a token on {page}. Then send it on the standard input: echo \"$TOKEN\" | mothtrap auth login --with-token"
        ),
    )
    .with_next(page)
}

/// Sends `POST /api/v1/auth/device`.
async fn start(client: &Client, login: &DeviceLogin) -> Result<DeviceAnswer, Error> {
    let mut body = json!({"client_name": login.client_name});
    if let Some(abilities) = &login.abilities {
        body["abilities"] = json!(abilities);
    }
    let response = client.send_any(Method::POST, DEVICE_PATH, Some(&body)).await?;
    let answer = response.json();
    match response.status {
        200..=299 => parse_device_code(&answer),
        400 => Err(start_refused(&answer)),
        404 => Err(no_device_login(client.server_version(), &login.token_page)),
        status => Err(Error::from_status(status, DEVICE_PATH, &response.body)),
    }
}

/// The error of a `400` on `POST /api/v1/auth/device` (exit 2).
fn start_refused(answer: &Value) -> Error {
    let description = server_text(&answer["error_description"]);
    match answer["error"].as_str() {
        Some("invalid_scope") => Error::usage(
            "invalid_abilities",
            format!("The server refused the abilities: {description}"),
            "Give product abilities in --abilities, for example --abilities issues:read,issues:write.",
        ),
        _ => Error::usage(
            "invalid_device_request",
            format!("The server refused the device login request: {description}"),
            "Give a --name of 1 to 255 characters, or leave out --name.",
        ),
    }
}

fn parse_device_code(answer: &Value) -> Result<DeviceAnswer, Error> {
    let invalid = |field: &str| {
        Error::new(
            Kind::Unexpected,
            format!("The answer of POST /api/v1/auth/device has no valid {field}."),
            "Check that the URL is a Mothtrap instance. Then report this problem to the administrator.",
        )
    };
    let device_code = answer["device_code"]
        .as_str()
        .filter(|code| !code.is_empty() && !code.chars().any(char::is_whitespace))
        .ok_or_else(|| invalid("device_code"))?;
    let user_code = answer["user_code"]
        .as_str()
        .map(one_line)
        .filter(|code| !code.trim().is_empty())
        .ok_or_else(|| invalid("user_code"))?;
    let verification_uri = web_url(&answer["verification_uri"]).ok_or_else(|| invalid("verification_uri"))?;
    let verification_uri_complete =
        web_url(&answer["verification_uri_complete"]).unwrap_or_else(|| verification_uri.clone());
    Ok(DeviceAnswer {
        device_code: Secret::new(device_code),
        user_code,
        verification_uri,
        verification_uri_complete,
        expires_in: answer["expires_in"].as_u64().unwrap_or(600).max(1),
        interval: answer["interval"].as_u64().unwrap_or(5).max(1),
    })
}

/// An http or https URL. The CLI opens no other scheme.
fn web_url(value: &Value) -> Option<Url> {
    let url = Url::parse(value.as_str()?).ok()?;
    matches!(url.scheme(), "http" | "https").then_some(url)
}

/// Shows the user code and the page, then opens the browser if it can.
fn show(code: &DeviceAnswer, login: &DeviceLogin, output: &Output) {
    let page = code.verification_uri_complete.as_str();
    let data = json!({
        "user_code": code.user_code,
        "verification_uri": code.verification_uri.as_str(),
        "verification_uri_complete": page,
        "expires_in": code.expires_in,
        "interval": code.interval,
    });
    let text = format!(
        "To log in, open this page in a browser and approve the login:\n\n  {page}\n\nMake sure that the page shows this code: {}\n",
        code.user_code
    );
    output.progress(COMMAND, "device_code", &data, &text);

    let messages = output.messages();
    let env = |key: &str| std::env::var(key).ok();
    match browser::skip_rule(login.no_browser, browser::needs_display(), env) {
        Some(skip) => messages.detail(&format!("The CLI does not open a browser, because {}.", skip.reason())),
        None => match browser::open(&code.verification_uri_complete) {
            Ok(()) => messages.info("The CLI opened the page in your browser."),
            Err(error) => messages.warn(&format!(
                "The CLI cannot open a browser ({error}). Open the page yourself."
            )),
        },
    }
    let minutes = code.expires_in.div_ceil(60);
    messages.info(&format!(
        "The CLI waits for the approval. The code expires in {minutes} minutes. Press Ctrl+C to stop."
    ));
}

/// Polls `POST /api/v1/auth/token` until the token comes, or until an error.
async fn poll(
    client: &Client,
    code: &DeviceAnswer,
    login: &DeviceLogin,
    output: &Output,
    pacer: &mut Pacer,
) -> Result<Secret, Error> {
    let messages = output.messages();
    let deadline = Duration::from_secs(code.expires_in);
    let mut interval = Duration::from_secs(code.interval);
    loop {
        messages.detail(&format!("The CLI waits {} s before the next poll.", interval.as_secs()));
        pacer.wait(interval).await;
        if pacer.elapsed() >= deadline {
            return Err(expired(&login.rerun));
        }
        let body = json!({"device_code": code.device_code.expose(), "grant_type": GRANT_TYPE});
        let response = client.send_any(Method::POST, TOKEN_PATH, Some(&body)).await?;
        if (200..300).contains(&response.status) {
            return parse_token(&response.json());
        }
        if response.status != 400 {
            return Err(Error::from_status(response.status, TOKEN_PATH, &response.body));
        }
        let answer = response.json();
        match answer["error"].as_str() {
            Some("authorization_pending") => {}
            Some("slow_down") => {
                interval += SLOW_DOWN_STEP;
                messages.detail(&format!(
                    "The server asks for slower polls. The new interval is {} s.",
                    interval.as_secs()
                ));
            }
            Some("access_denied") => return Err(denied(&login.rerun)),
            Some("expired_token") => return Err(expired(&login.rerun)),
            Some("invalid_grant") => return Err(invalid_grant(&login.rerun)),
            other => {
                return Err(Error::new(
                    Kind::Unexpected,
                    format!(
                        "The server refused the poll with the error {}: {}",
                        other.map_or_else(|| "-".to_owned(), one_line),
                        server_text(&answer["error_description"])
                    ),
                    "Report this problem to the Mothtrap CLI project.",
                )
                .with_code("device_poll_error"));
            }
        }
    }
}

/// The token of the `200` answer of a poll.
fn parse_token(answer: &Value) -> Result<Secret, Error> {
    answer["access_token"]
        .as_str()
        .map(str::trim)
        .filter(|token| !token.is_empty() && !token.chars().any(char::is_whitespace))
        .map(Secret::new)
        .ok_or_else(|| {
            Error::new(
                Kind::Unexpected,
                "The answer of POST /api/v1/auth/token has no access_token.",
                "Run the command again. If it fails again, report this problem to the administrator.",
            )
        })
}

/// A person denied the login (exit 11).
fn denied(rerun: &str) -> Error {
    Error::new(
        Kind::TokenRejected,
        "A person denied the login on the approval page. The CLI stores nothing.",
        "If the login is yours, run the command again. Then approve the login on the page.",
    )
    .with_code("access_denied")
    .with_next(rerun)
}

/// The code expired before the approval (exit 15).
fn expired(rerun: &str) -> Error {
    Error::new(
        Kind::PersonMustAct,
        "The device code expired before a person approved the login. The CLI stores nothing.",
        "Run the command again. Then approve the login on the page before the code expires.",
    )
    .with_code("expired_token")
    .with_next(rerun)
}

/// The server does not know the code, or gave its token already (exit 15).
fn invalid_grant(rerun: &str) -> Error {
    Error::new(
        Kind::PersonMustAct,
        "The server does not accept the device code. The code is not valid, or an earlier poll got its token.",
        "Start a new login: run the command again.",
    )
    .with_code("invalid_grant")
    .with_next(rerun)
}

/// A server text on one line, at most 300 characters.
fn one_line(text: &str) -> String {
    text.chars()
        .map(|character| if character.is_control() { ' ' } else { character })
        .take(300)
        .collect()
}

fn server_text(value: &Value) -> String {
    value
        .as_str()
        .map(one_line)
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| "no description.".to_owned())
}

/// The default `client_name`: `mothtrap-cli on <host name>`.
pub fn default_client_name() -> String {
    format!("mothtrap-cli on {}", host_name())
}

/// The name of this computer, with no new crate. Windows sets `COMPUTERNAME`,
/// Linux has `/proc/sys/kernel/hostname`, and each system has the `hostname`
/// program.
fn host_name() -> String {
    let found = std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::fs::read_to_string("/proc/sys/kernel/hostname").ok())
        .or_else(|| {
            std::process::Command::new("hostname")
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        });
    clean_host_name(found.as_deref())
}

/// The host name on one line, at most 64 characters. No name gives
/// `unknown host`.
fn clean_host_name(name: Option<&str>) -> String {
    let name: String = name
        .unwrap_or_default()
        .trim()
        .chars()
        .filter(|character| !character.is_control())
        .take(64)
        .collect();
    if name.trim().is_empty() {
        "unknown host".to_owned()
    } else {
        name.trim().to_owned()
    }
}

/// The waits of the poll loop. In the tests, [`FAKE_SLEEP_ENV`] makes the
/// waits count time with no real wait.
#[derive(Debug)]
pub struct Pacer {
    fake: bool,
    started: Instant,
    slept: Duration,
}

impl Pacer {
    pub fn new(fake: bool) -> Self {
        Self {
            fake,
            started: Instant::now(),
            slept: Duration::ZERO,
        }
    }

    /// A real pacer, or a fake pacer when [`FAKE_SLEEP_ENV`] is `1`.
    pub fn from_env() -> Self {
        Self::new(std::env::var(FAKE_SLEEP_ENV).is_ok_and(|value| value == "1"))
    }

    /// Waits `time`. A fake pacer only adds `time` to its clock.
    pub async fn wait(&mut self, time: Duration) {
        self.slept += time;
        if !self.fake {
            tokio::time::sleep(time).await;
        }
    }

    /// The time since the start. A fake pacer counts only its waits.
    pub fn elapsed(&self) -> Duration {
        if self.fake { self.slept } else { self.started.elapsed() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_device_code_needs_a_web_page() {
        let code = parse_device_code(&json!({
            "device_code": "abc",
            "user_code": "BCDF-GHJK",
            "verification_uri": "https://x.example/device",
            "verification_uri_complete": "javascript:alert(1)",
            "expires_in": 600,
            "interval": 0,
        }))
        .expect("a device code");

        assert_eq!(code.verification_uri_complete.as_str(), "https://x.example/device");
        assert_eq!(code.interval, 1, "the interval is at least 1 s");
        for page in ["file:///etc/passwd", "not a url"] {
            let error = parse_device_code(&json!({
                "device_code": "abc",
                "user_code": "BCDF-GHJK",
                "verification_uri": page,
            }))
            .expect_err("no web page");
            assert_eq!(error.exit_code(), 1, "{page}");
        }
    }

    #[test]
    fn the_debug_text_hides_the_device_code() {
        let code = parse_device_code(&json!({
            "device_code": "secret-device-code",
            "user_code": "BCDF-GHJK",
            "verification_uri": "https://x.example/device",
        }))
        .expect("a device code");

        assert!(!format!("{code:?}").contains("secret-device-code"));
    }

    #[test]
    fn the_token_needs_one_word() {
        assert_eq!(
            parse_token(&json!({"access_token": "9|abc"}))
                .expect("a token")
                .expose(),
            "9|abc"
        );
        for answer in [json!({}), json!({"access_token": ""}), json!({"access_token": "a b"})] {
            assert_eq!(parse_token(&answer).expect_err("no token").exit_code(), 1, "{answer}");
        }
    }

    #[test]
    fn the_poll_errors_have_their_exit_codes() {
        let rerun = "mothtrap auth login --url https://x.example";
        assert_eq!(denied(rerun).exit_code(), 11);
        assert_eq!(expired(rerun).exit_code(), 15);
        assert_eq!(invalid_grant(rerun).exit_code(), 15);
        assert_eq!(expired(rerun).next(), Some(rerun));
        assert_eq!(
            no_device_login(Some("0.7.0"), "https://x.example/settings/tokens").exit_code(),
            33
        );
    }

    #[test]
    fn the_host_name_is_one_short_line() {
        assert_eq!(clean_host_name(Some("laptop\n")), "laptop");
        assert_eq!(clean_host_name(Some(" \n")), "unknown host");
        assert_eq!(clean_host_name(None), "unknown host");
        assert_eq!(clean_host_name(Some(&"a".repeat(100))).len(), 64);
        assert!(default_client_name().starts_with("mothtrap-cli on "));
    }

    #[tokio::test]
    async fn a_fake_pacer_counts_time_with_no_wait() {
        let mut pacer = Pacer::new(true);
        let started = Instant::now();

        pacer.wait(Duration::from_secs(600)).await;

        assert_eq!(pacer.elapsed(), Duration::from_secs(600));
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
