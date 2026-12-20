//! `mothtrap doctor`: check the setup of the client CLI on this computer.
//!
//! This is the client doctor. The server binary has its own `doctor` and
//! `doctor --fix`, which run in the container. The guard sends
//! `mothtrap doctor --fix` to `docker exec`.
//!
//! Each check gives `ok`, `warn`, `fail` or `skip`, a message and a fix. A
//! warning keeps exit 0. A failure gives the exit code of its cause: 10 to 15
//! for the token, 30 to 33 for the server, and 1 for the other causes
//! (section 3.3 of the plan). The first failure sets the exit code.

use std::path::Path;
use std::process::Command;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use clap::Args;
use reqwest::Method;
use serde_json::{Value, json};

use crate::client::{self, Client};
use crate::commands::me::{self, MIN_SERVER_VERSION};
use crate::commands::skills::status::{self as skills_status, Overall};
use crate::commands::{Context, Reply, auth, projects};
use crate::config::{self, Settings, UserConfig};
use crate::error::{Error, Kind};
use crate::output::{self, Messages};
use crate::registry::{self, Meta};

/// The registry entry of `mothtrap doctor`.
pub const META: Meta = Meta {
    path: &["doctor"],
    examples: &[
        "mothtrap doctor",
        "mothtrap doctor --project shop",
        "MOTHTRAP_URL=https://errors.example.com mothtrap doctor --json",
    ],
    endpoint: Some(
        "GET /healthz, GET /api/v1/me (server v0.7.0) and GET /api/v1/projects/{project}. On an older server, GET /api/v1/projects?per_page=1 checks the token.",
    ),
    ability: None,
    data: "{url, checks[{name, status, ok, message, fix}], summary{ok, warn, fail, skip}}",
    exit_codes: &[
        Kind::Unexpected,
        Kind::Usage,
        Kind::NoCredentials,
        Kind::TokenRejected,
        Kind::MissingAbility,
        Kind::RoleTooLow,
        Kind::Server,
        Kind::Network,
        Kind::RateLimited,
        Kind::ServerTooOld,
    ],
    writes: false,
    needs_person: false,
};

/// A token that expires in fewer days than this gives a warning.
const EXPIRY_WARNING_DAYS: i64 = 7;

/// A clock difference of more seconds than this gives a warning.
const CLOCK_WARNING_SECONDS: i64 = 120;

/// The arguments of `mothtrap doctor`. The command has no flags of its own.
#[derive(Debug, Clone, Default, Args)]
pub struct DoctorArgs {}

/// The result of one check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Ok,
    Warn,
    Fail,
    Skip,
}

impl Status {
    fn name(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Warn => "warn",
            Self::Fail => "fail",
            Self::Skip => "skip",
        }
    }
}

/// One check.
#[derive(Debug, Clone)]
struct Check {
    name: &'static str,
    status: Status,
    message: String,
    fix: Option<String>,
    /// The error of a failed check. It goes into `errors`.
    error: Option<Error>,
}

impl Check {
    fn ok(name: &'static str, message: impl Into<String>) -> Self {
        Self {
            name,
            status: Status::Ok,
            message: message.into(),
            fix: None,
            error: None,
        }
    }

    fn warn(name: &'static str, message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            name,
            status: Status::Warn,
            message: message.into(),
            fix: Some(fix.into()),
            error: None,
        }
    }

    fn skip(name: &'static str, message: impl Into<String>) -> Self {
        Self {
            name,
            status: Status::Skip,
            message: message.into(),
            fix: None,
            error: None,
        }
    }

    fn fail(name: &'static str, error: Error) -> Self {
        let error = exit_class(error);
        Self {
            name,
            status: Status::Fail,
            message: error.message().to_owned(),
            fix: Some(error.fix().to_owned()),
            error: Some(error),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "status": self.status.name(),
            "ok": self.status != Status::Fail,
            "message": self.message,
            "fix": self.fix,
        })
    }
}

/// The error of a failed check with the exit code of section 3.3: a usage
/// error, 10 to 15 and 30 to 33 keep their code. Each other kind exits 1.
fn exit_class(error: Error) -> Error {
    if matches!(error.exit_code(), 2 | 10..=19 | 30..=39) {
        return error;
    }
    let mut mapped = Error::new(Kind::Unexpected, error.message(), error.fix()).with_code(error.code());
    if let Some(next) = error.next() {
        mapped = mapped.with_next(next);
    }
    mapped
}

/// What the server checks learn. The later checks read it.
#[derive(Debug, Default)]
struct Found {
    /// The instance URL, if it is valid.
    base: Option<String>,
    /// False when the server does not answer at all.
    reachable: bool,
    /// A client with a token that the server accepts.
    client: Option<Client>,
    /// The answer of `GET /api/v1/me`.
    me: Option<me::Me>,
    /// The `Mothtrap-Version` header.
    server_version: Option<String>,
    /// The `Date` header of the server.
    date: Option<String>,
}

/// Runs the command. The data is `{url, checks, summary}`.
pub async fn run(_args: &DoctorArgs, context: &Context) -> Result<Reply, Error> {
    let messages = context.output.messages();
    let user_file = config::user_config_path();
    let mut checks = vec![config_file_check(user_file.as_deref())];
    let settings = match context.settings() {
        Ok(settings) => settings,
        Err(error) => {
            if checks[0].status != Status::Fail {
                checks[0] = Check::fail("config_file", error);
            }
            Settings::default()
        }
    };

    let mut found = Found::default();
    checks.push(url_check(&settings, &mut found));
    match found.base.clone() {
        Some(base) => {
            checks.push(reachable_check(&base, messages, &mut found).await);
            if found.reachable {
                checks.push(token_check(&base, &settings, messages, &mut found).await);
                checks.push(server_version_check(&base, messages, &found).await);
                checks.push(expiry_check(&base, found.me.as_ref()));
                checks.push(abilities_check(&base, found.me.as_ref()));
                checks.push(project_check(&settings, found.client.as_ref()).await);
                checks.push(clock_check(found.date.as_deref()));
            } else {
                skip_server_checks(&mut checks, "The server does not answer.");
            }
        }
        None => {
            checks.push(Check::skip("reachable", "No valid URL."));
            skip_server_checks(&mut checks, "No valid URL.");
        }
    }
    checks.push(git_check());
    checks.push(skills_check());

    let data = json!({
        "url": found.base,
        "checks": checks.iter().map(Check::to_json).collect::<Vec<_>>(),
        "summary": {
            "ok": count(&checks, Status::Ok),
            "warn": count(&checks, Status::Warn),
            "fail": count(&checks, Status::Fail),
            "skip": count(&checks, Status::Skip),
        },
    });
    let text = text(&checks);
    let errors: Vec<Error> = checks.into_iter().filter_map(|check| check.error).collect();
    if errors.is_empty() {
        Ok(Reply::Text { data, text })
    } else {
        Ok(Reply::Partial { data, text, errors })
    }
}

fn count(checks: &[Check], status: Status) -> usize {
    checks.iter().filter(|check| check.status == status).count()
}

fn skip_server_checks(checks: &mut Vec<Check>, reason: &str) {
    for name in [
        "token",
        "server_version",
        "token_expiry",
        "abilities",
        "project",
        "clock",
    ] {
        checks.push(Check::skip(name, reason));
    }
}

/// The user config file: it parses, and only its owner can read it.
fn config_file_check(path: Option<&Path>) -> Check {
    const NAME: &str = "config_file";
    let Some(path) = path else {
        return Check::skip(NAME, "The CLI cannot find the config folder. HOME is not set.");
    };
    let stored = match UserConfig::load(path) {
        Ok(Some(stored)) => stored,
        Ok(None) => {
            return Check::skip(
                NAME,
                format!("{} does not exist. auth login creates it.", path.display()),
            );
        }
        Err(error) => return Check::fail(NAME, error),
    };
    mode_check(path, &stored)
}

#[cfg(unix)]
fn mode_check(path: &Path, stored: &UserConfig) -> Check {
    use std::os::unix::fs::PermissionsExt;

    const NAME: &str = "config_file";
    let mode = match std::fs::metadata(path) {
        Ok(metadata) => metadata.permissions().mode() & 0o777,
        Err(error) => {
            return Check::fail(
                NAME,
                Error::file(
                    "config_error",
                    format!("Cannot read the mode of {} ({error}).", path.display()),
                    "Check the path and its permissions.",
                ),
            );
        }
    };
    // The read, write and run bits of the group and of the other users.
    let shared_bits = mode & 0o077;
    if shared_bits == 0 {
        return Check::ok(NAME, format!("{} has mode {mode:o}.", path.display()));
    }
    let message = format!(
        "{} has mode {mode:o}. Other users of this computer can read it.",
        path.display()
    );
    let fix = format!("Run chmod 600 {}.", path.display());
    if stored.token.is_some() {
        Check::fail(
            NAME,
            Error::file("config_file_mode", format!("{message} It holds a token."), fix),
        )
    } else {
        Check::warn(NAME, message, fix)
    }
}

#[cfg(not(unix))]
fn mode_check(path: &Path, _stored: &UserConfig) -> Check {
    Check::ok(
        "config_file",
        format!(
            "{} is valid. Windows keeps it in the folder of the user.",
            path.display()
        ),
    )
}

/// The instance URL: it exists, it is valid, and it uses https to a remote host.
fn url_check(settings: &Settings, found: &mut Found) -> Check {
    const NAME: &str = "url";
    let Some(url) = settings.url.as_ref() else {
        return Check::fail(NAME, Error::no_url());
    };
    let base = match client::base_url(&url.value) {
        Ok(base) => base,
        Err(error) => return Check::fail(NAME, error),
    };
    found.base = Some(base.clone());
    if client::is_plain_http_remote(&base) {
        return Check::warn(
            NAME,
            format!(
                "{base} (from {}) uses http. The token goes over the network as plain text.",
                url.source
            ),
            "Use the https address of the instance.",
        );
    }
    Check::ok(NAME, format!("{base} (from {}).", url.source))
}

/// `GET /healthz` with no token.
async fn reachable_check(base: &str, messages: Messages, found: &mut Found) -> Check {
    const NAME: &str = "reachable";
    let started = Instant::now();
    let probe = match client::probe(base, "/healthz", messages).await {
        Ok(probe) => probe,
        Err(error) => return Check::fail(NAME, error),
    };
    found.reachable = true;
    found.date = probe.date;
    let elapsed = started.elapsed().as_millis();
    match probe.status {
        200 => Check::ok(NAME, format!("GET /healthz answered 200 in {elapsed} ms.")),
        500..=599 => Check::fail(
            NAME,
            Error::new(
                Kind::Server,
                format!(
                    "GET /healthz answered HTTP {}. The server or its database does not work.",
                    probe.status
                ),
                "Read the server log with docker logs, or tell the administrator of the instance.",
            )
            .with_code("server_unhealthy"),
        ),
        status => Check::warn(
            NAME,
            format!("GET /healthz answered HTTP {status}. The URL can point to a proxy or to another app."),
            "Make sure that the URL is the address of the Mothtrap instance.",
        ),
    }
}

/// The token: it exists, and the server accepts it. On a server with no
/// `GET /api/v1/me`, the project list checks the token.
async fn token_check(base: &str, settings: &Settings, messages: Messages, found: &mut Found) -> Check {
    const NAME: &str = "token";
    let page = me::token_page(base);
    let Some(token) = settings.token.as_ref() else {
        return Check::fail(NAME, Error::no_token(base));
    };
    let client = match Client::new(base, token.value.clone(), messages) {
        Ok(client) => client,
        Err(error) => return Check::fail(NAME, error),
    };
    let fix = format!("Update the server to {MIN_SERVER_VERSION} or later.");
    let result = me::fetch(&client, "doctor", &fix).await;
    found.server_version = client.server_version().map(str::to_owned);
    let check = match result {
        Ok(me) => {
            let check = Check::ok(
                NAME,
                format!(
                    "The token {} (from {}) works for {} <{}>.",
                    output::cell(&me.data["token"]["name"]),
                    token.source,
                    output::cell(&me.data["user"]["name"]),
                    output::cell(&me.data["user"]["email"]),
                ),
            );
            if me.date.is_some() {
                found.date.clone_from(&me.date);
            }
            found.me = Some(me);
            check
        }
        Err(error) if error.kind() == Kind::ServerTooOld => {
            match client.send(Method::GET, "/projects?per_page=1", None).await {
                Ok(response) => {
                    if response.date.is_some() {
                        found.date = response.date;
                    }
                    Check::warn(
                        NAME,
                        format!(
                            "The token (from {}) works. The server has no GET /api/v1/me, so the CLI cannot read the abilities and the expiry of the token.",
                            token.source
                        ),
                        fix,
                    )
                }
                Err(error) if error.kind() == Kind::MissingAbility => Check::warn(
                    NAME,
                    format!(
                        "The token (from {}) works, but it does not have projects:read. The server has no GET /api/v1/me, so the CLI cannot read the other abilities.",
                        token.source
                    ),
                    fix,
                ),
                Err(error) if error.kind() == Kind::TokenRejected => {
                    return Check::fail(NAME, auth::token_rejected(&page, Some(&token.source)));
                }
                Err(error) => return Check::fail(NAME, error),
            }
        }
        Err(error) if error.kind() == Kind::TokenRejected => {
            return Check::fail(NAME, auth::token_rejected(&page, Some(&token.source)));
        }
        Err(error) => return Check::fail(NAME, error),
    };
    found.client = Some(client);
    check
}

/// The `Mothtrap-Version` header and the minimum server version.
async fn server_version_check(base: &str, messages: Messages, found: &Found) -> Check {
    const NAME: &str = "server_version";
    let header = match found.server_version.clone() {
        Some(version) => Some(version),
        // With no accepted token, an answer with no token also has the header.
        None if found.client.is_none() => client::probe(base, "/api/v1/me", messages)
            .await
            .ok()
            .and_then(|probe| probe.server_version),
        None => None,
    };
    let cli = env!("CARGO_PKG_VERSION");
    let Some(version) = header else {
        return Check::fail(
            NAME,
            Error::new(
                Kind::ServerTooOld,
                format!(
                    "The server sent no Mothtrap-Version header. The server is older than {MIN_SERVER_VERSION}, or a proxy removes the header."
                ),
                format!("Update the server to {MIN_SERVER_VERSION} or later. CLI {cli} needs it."),
            ),
        );
    };
    let Some(parsed) = parse_version(&version) else {
        return Check::warn(
            NAME,
            format!("The server version {version} is not a version that the CLI can read."),
            format!("Make sure that the server is {MIN_SERVER_VERSION} or later."),
        );
    };
    let minimum = parse_version(MIN_SERVER_VERSION).unwrap_or((0, 7, 0));
    if parsed < minimum {
        return Check::fail(
            NAME,
            Error::new(
                Kind::ServerTooOld,
                format!("The server is Mothtrap {version}. CLI {cli} needs {MIN_SERVER_VERSION} or later."),
                format!("Update the server to {MIN_SERVER_VERSION} or later."),
            ),
        );
    }
    Check::ok(
        NAME,
        format!("The server is Mothtrap {version}. The CLI needs {MIN_SERVER_VERSION} or later."),
    )
}

/// The expiry of the token, from `GET /api/v1/me`.
fn expiry_check(base: &str, me: Option<&me::Me>) -> Check {
    const NAME: &str = "token_expiry";
    let Some(me) = me else {
        return Check::skip(NAME, "The CLI has no answer of GET /api/v1/me.");
    };
    let unreadable = |text: &str| {
        Check::warn(
            NAME,
            format!("The expiry {text} is not a time that the CLI can read."),
            "Read the expiry on the token page of the dashboard.",
        )
    };
    let expires_at = match &me.data["token"]["expires_at"] {
        Value::Null => return Check::ok(NAME, "The token does not expire."),
        Value::String(text) => text.clone(),
        other => return unreadable(&other.to_string()),
    };
    let (Some(expiry), Some(now)) = (parse_rfc3339(&expires_at), now_seconds()) else {
        return unreadable(&expires_at);
    };
    let page = me::token_page(base);
    let left = expiry - now;
    let days = left / 86_400;
    if left <= 0 {
        return Check::fail(
            NAME,
            Error::new(
                Kind::TokenRejected,
                format!("The token expired at {expires_at}."),
                format!("Create a new token on {page}. Then run mothtrap auth login --with-token."),
            )
            .with_code("token_expired")
            .with_next(page),
        );
    }
    if days < EXPIRY_WARNING_DAYS {
        return Check::warn(
            NAME,
            format!("The token expires at {expires_at}, in {days} days."),
            format!("Create a new token on {page} before {expires_at}. Then run mothtrap auth login --with-token."),
        );
    }
    Check::ok(NAME, format!("The token expires at {expires_at}, in {days} days."))
}

/// The abilities of the token against the ability of each command.
fn abilities_check(base: &str, me: Option<&me::Me>) -> Check {
    const NAME: &str = "abilities";
    let Some(me) = me else {
        return Check::skip(NAME, "The CLI has no answer of GET /api/v1/me.");
    };
    let abilities = me.abilities();
    let mut missing: Vec<(&str, Vec<String>)> = Vec::new();
    for meta in registry::REGISTRY {
        let Some(ability) = meta.ability else { continue };
        if abilities.iter().any(|have| have == ability) {
            continue;
        }
        match missing.iter_mut().find(|(name, _)| *name == ability) {
            Some((_, commands)) => commands.push(meta.name()),
            None => missing.push((ability, vec![meta.name()])),
        }
    }
    if missing.is_empty() {
        return Check::ok(
            NAME,
            format!(
                "The token has each ability of the CLI commands: {}.",
                abilities.join(", ")
            ),
        );
    }
    let names: Vec<&str> = missing.iter().map(|(name, _)| *name).collect();
    let commands: Vec<String> = missing
        .iter()
        .flat_map(|(_, commands)| commands.iter().cloned())
        .collect();
    Check::warn(
        NAME,
        format!(
            "The token does not have {}. These commands cannot run: {}.",
            names.join(", "),
            commands.join(", ")
        ),
        format!(
            "If you need these commands, create a token with {} on {}.",
            names.join(", "),
            me::token_page(base)
        ),
    )
}

/// The default project: it is set, and the token can see it.
async fn project_check(settings: &Settings, client: Option<&Client>) -> Check {
    const NAME: &str = "project";
    let Some(project) = settings.project.as_ref() else {
        return Check::warn(
            NAME,
            "No default project. Each project command then needs --project.",
            "Pass --project, set MOTHTRAP_PROJECT, or add \"project\" to .mothtrap.json.",
        );
    };
    let Some(client) = client else {
        return Check::skip(NAME, "The token check did not pass.");
    };
    let wanted = project.value.trim();
    let result = async {
        let id = projects::resolve_id(client, wanted).await?;
        let answer = client
            .send(Method::GET, &format!("/projects/{id}"), None)
            .await
            .map_err(|error| match error.kind() {
                Kind::NotFound => projects::id_not_found(id),
                _ => error,
            })?
            .json();
        Ok::<_, Error>(answer)
    }
    .await;
    match result {
        Ok(answer) => Check::ok(
            NAME,
            format!(
                "The project {} (id {}, from {}) exists.",
                output::cell(&answer["data"]["slug"]),
                output::cell(&answer["data"]["id"]),
                project.source
            ),
        ),
        Err(error) if error.kind() == Kind::MissingAbility => Check::warn(
            NAME,
            format!("The token does not have projects:read, so the CLI cannot check the project {wanted}."),
            "Use a token with projects:read to check the project.",
        ),
        Err(error) => Check::fail(
            NAME,
            error.with_subject(&format!("The project from {}", project.source)),
        ),
    }
}

/// The clock of this computer against the `Date` header of the server.
fn clock_check(date: Option<&str>) -> Check {
    const NAME: &str = "clock";
    let Some(date) = date else {
        return Check::skip(NAME, "The server sent no Date header.");
    };
    let (Some(server), Some(now)) = (parse_http_date(date), now_seconds()) else {
        return Check::skip(
            NAME,
            format!("The Date header {date} is not a time that the CLI can read."),
        );
    };
    let skew = now - server;
    if skew.abs() <= CLOCK_WARNING_SECONDS {
        return Check::ok(
            NAME,
            format!(
                "The clock of this computer and the server clock differ by {} s.",
                skew.abs()
            ),
        );
    }
    let direction = if skew > 0 { "ahead of" } else { "behind" };
    Check::warn(
        NAME,
        format!(
            "The clock of this computer is {} s {direction} the server clock.",
            skew.abs()
        ),
        "Set the clock of this computer with NTP. A wrong clock changes the expiry check and the times of issues mute --for.",
    )
}

/// The git commit of the current folder. A release name can use it.
fn git_check() -> Check {
    const NAME: &str = "git";
    match Command::new("git").args(["rev-parse", "--short", "HEAD"]).output() {
        Ok(result) if result.status.success() => {
            let commit = String::from_utf8_lossy(&result.stdout).trim().to_owned();
            Check::ok(
                NAME,
                format!("The current folder is in a git repository at commit {commit}."),
            )
        }
        Ok(_) => Check::skip(NAME, "The current folder is not in a git repository with a commit."),
        Err(_) => Check::skip(NAME, "git is not installed."),
    }
}

/// The agent skills: installed and equal to this CLI version. It is the scan
/// of `skills status`. A missing or outdated skill gives a warning.
fn skills_check() -> Check {
    const NAME: &str = "skills";
    let summary = match skills_status::summary() {
        Ok(summary) => summary,
        Err(error) => return Check::warn(NAME, error.message(), error.fix()),
    };
    let dirs = |state: Overall| {
        summary
            .installed
            .iter()
            .filter(|installed| installed.state == state)
            .map(|installed| installed.location.dir.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    };
    match summary.state {
        Overall::NotInstalled => Check::warn(
            NAME,
            "The agent skills are not installed in the project or in the home folder.",
            "Run mothtrap skills install.",
        ),
        Overall::Current => Check::ok(
            NAME,
            format!(
                "The agent skills of version {} are current in {}.",
                crate::skills::VERSION,
                dirs(Overall::Current)
            ),
        ),
        Overall::Outdated => {
            let commands: Vec<String> = summary
                .installed
                .iter()
                .filter(|installed| installed.state == Overall::Outdated)
                .map(|installed| installed.location.install_command())
                .collect();
            Check::warn(
                NAME,
                format!("The agent skills are outdated in {}.", dirs(Overall::Outdated)),
                format!("Run {}.", commands.join(" and ")),
            )
        }
        Overall::Modified => Check::warn(
            NAME,
            format!("A person changed some skill files in {}.", dirs(Overall::Modified)),
            "Keep the changes, or run mothtrap skills install --force to replace them.",
        ),
    }
}

fn text(checks: &[Check]) -> String {
    let width = checks.iter().map(|check| check.name.len()).max().unwrap_or_default();
    let mut lines = Vec::new();
    for check in checks {
        lines.push(format!(
            "{:<5} {:<width$}  {}",
            check.status.name(),
            check.name,
            check.message
        ));
        if let (Some(fix), Status::Warn | Status::Fail) = (&check.fix, check.status) {
            lines.push(format!("{:<5} {:<width$}  fix: {fix}", "", ""));
        }
    }
    lines.push(format!(
        "\n{} ok, {} warnings, {} failures, {} skipped.",
        count(checks, Status::Ok),
        count(checks, Status::Warn),
        count(checks, Status::Fail),
        count(checks, Status::Skip)
    ));
    lines.join("\n")
}

/// The major, minor and patch numbers of a version such as `0.7.0`,
/// `v0.7.1` or `0.7.0-beta.1`. The pre-release part does not count, so a
/// beta of v0.7.0 has the routes of v0.7.0.
fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let text = text.trim().trim_start_matches('v');
    let core = text.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().map_or(Some(0), |part| part.parse().ok())?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// The seconds since 1970 now, in UTC.
fn now_seconds() -> Option<i64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|time| i64::try_from(time.as_secs()).ok())
}

/// The day number since 1970-01-01 of a date in the proleptic Gregorian
/// calendar. This is the `days_from_civil` algorithm of Howard Hinnant.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let month_index = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn seconds_of(year: i64, month: i64, day: i64, hour: i64, minute: i64, second: i64) -> Option<i64> {
    let valid = (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && (0..=23).contains(&hour)
        && (0..=59).contains(&minute)
        && (0..=60).contains(&second);
    valid.then(|| days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// The seconds since 1970 of an RFC 3339 time, for example
/// `2027-03-19T10:00:00Z`, `2027-03-19T10:00:00.5Z` or
/// `2027-03-19T10:00:00+00:00`.
fn parse_rfc3339(text: &str) -> Option<i64> {
    let text = text.trim();
    let number = |start: usize, end: usize| -> Option<i64> {
        let part = text.get(start..end)?;
        if part.bytes().all(|byte| byte.is_ascii_digit()) {
            part.parse().ok()
        } else {
            None
        }
    };
    let bytes = text.as_bytes();
    if bytes.len() < 20 || bytes[4] != b'-' || bytes[7] != b'-' || !matches!(bytes[10], b'T' | b't' | b' ') {
        return None;
    }
    let base = seconds_of(
        number(0, 4)?,
        number(5, 7)?,
        number(8, 10)?,
        number(11, 13)?,
        number(14, 16)?,
        number(17, 19)?,
    )?;
    let mut rest = text.get(19..)?;
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
        rest = &fraction[digits..];
    }
    let offset = match rest {
        "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes().first()? {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let (hours, minutes) = rest.get(1..)?.split_once(':')?;
            sign * (hours.parse::<i64>().ok()? * 3_600 + minutes.parse::<i64>().ok()? * 60)
        }
    };
    Some(base - offset)
}

/// The seconds since 1970 of an HTTP date, for example
/// `Sat, 19 Dec 2026 10:00:00 GMT` (the IMF-fixdate of RFC 9110).
fn parse_http_date(text: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut words = text.split_whitespace();
    let _weekday = words.next()?;
    let day: i64 = words.next()?.parse().ok()?;
    let month_name = words.next()?;
    let month = MONTHS.iter().position(|name| *name == month_name)? as i64 + 1;
    let year: i64 = words.next()?.parse().ok()?;
    let mut time = words.next()?.split(':');
    let hour: i64 = time.next()?.parse().ok()?;
    let minute: i64 = time.next()?.parse().ok()?;
    let second: i64 = time.next()?.parse().ok()?;
    if words.next()? != "GMT" {
        return None;
    }
    seconds_of(year, month, day, hour, minute, second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_has_three_numbers_and_ignores_the_pre_release() {
        assert_eq!(parse_version("0.7.0"), Some((0, 7, 0)));
        assert_eq!(parse_version("v0.7.1"), Some((0, 7, 1)));
        assert_eq!(parse_version("0.7.0-beta.1"), Some((0, 7, 0)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("dev"), None);
        assert_eq!(parse_version("1.2.3.4"), None);
        assert!(parse_version("0.6.9") < parse_version(MIN_SERVER_VERSION));
    }

    #[test]
    fn rfc_3339_times_give_the_seconds_since_1970() {
        assert_eq!(parse_rfc3339("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_rfc3339("2026-12-19T00:00:00Z"), Some(1_797_638_400));
        assert_eq!(parse_rfc3339("2026-12-19T00:00:00.250Z"), Some(1_797_638_400));
        assert_eq!(parse_rfc3339("2026-12-19T01:00:00+01:00"), Some(1_797_638_400));
        assert_eq!(parse_rfc3339("2024-02-29T23:59:59Z"), Some(1_709_251_199));
        for text in ["", "2026-12-19", "2026-13-19T00:00:00Z", "2026-12-19T00:00:00", "soon"] {
            assert_eq!(parse_rfc3339(text), None, "{text:?}");
        }
    }

    #[test]
    fn http_dates_give_the_seconds_since_1970() {
        assert_eq!(parse_http_date("Sat, 19 Dec 2026 00:00:00 GMT"), Some(1_797_638_400));
        assert_eq!(parse_http_date("Sat, 01 Jan 2000 00:00:00 GMT"), Some(946_684_800));
        assert_eq!(parse_http_date("Sat, 19 Dec 2026 00:00:00 PST"), None);
        assert_eq!(parse_http_date("yesterday"), None);
    }

    #[test]
    fn other_failures_exit_1_and_keep_their_code() {
        let error = exit_class(projects::id_not_found(9));
        assert_eq!(error.exit_code(), 1);
        assert_eq!(error.code(), "project_not_found");
        assert_eq!(exit_class(Error::no_url()).exit_code(), 10);
        assert_eq!(exit_class(Error::from_status(503, "/x", b"")).exit_code(), 30);
    }

    #[test]
    fn the_clock_check_warns_on_a_large_difference() {
        assert_eq!(clock_check(None).status, Status::Skip);
        assert_eq!(clock_check(Some("Sat, 01 Jan 2000 00:00:00 GMT")).status, Status::Warn);
    }

    #[test]
    fn the_text_shows_the_fix_of_a_warning() {
        let checks = [
            Check::ok("url", "https://x.example (from flag)."),
            Check::warn("project", "No default project.", "Pass --project."),
        ];

        assert_eq!(
            text(&checks),
            "ok    url      https://x.example (from flag).\n\
             warn  project  No default project.\n\
             \x20              fix: Pass --project.\n\
             \n1 ok, 1 warnings, 0 failures, 0 skipped."
        );
    }
}
