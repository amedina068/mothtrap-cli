//! The shared helper of `GET /api/v1/me` (server slice S1). `auth login`,
//! `auth status`, `doctor` and `issues assign --to me` use it.
//!
//! Server v0.7.0 adds the route. An older server answers 404, and the helper
//! gives exit 33 with the minimum server version.
//!
//! The module also has the feature gate of the later server versions:
//! [`Feature`], [`supports`] and [`server_supports`].

use reqwest::Method;
use serde_json::Value;

use crate::client::Client;
use crate::error::{Error, Kind};

/// The first server version with `GET /api/v1/me`, the token page and the
/// `Mothtrap-Version` header. CLI 0.1.x needs this version.
pub const MIN_SERVER_VERSION: &str = "v0.7.0";

/// The path of the dashboard page that creates API tokens (server slice S2).
pub const TOKEN_PAGE_PATH: &str = "/settings/tokens";

/// The URL of the token page of the instance at `url`.
pub fn token_page(url: &str) -> String {
    format!("{}{TOKEN_PAGE_PATH}", url.trim_end_matches('/'))
}

/// The answer of `GET /api/v1/me`.
#[derive(Debug, Clone, PartialEq)]
pub struct Me {
    /// `data` of the answer: `{user, organizations, token, server}`.
    pub data: Value,
    /// The `Mothtrap-Version` header.
    pub server_version: Option<String>,
    /// The `Date` header.
    pub date: Option<String>,
}

impl Me {
    /// The id of the user of the token.
    pub fn user_id(&self) -> Option<u64> {
        self.data["user"]["id"].as_u64()
    }

    /// The abilities of the token.
    pub fn abilities(&self) -> Vec<String> {
        self.data["token"]["abilities"]
            .as_array()
            .map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default()
    }
}

/// Sends `GET /api/v1/me`. `what` names the command or the flag that needs
/// the route, for example `--to me`. `fix` is the fix of the 404 error.
///
/// - 404: exit 33 (the server is older than v0.7.0).
/// - 403: exit 12 (the token has no product ability, for example a token with
///   only `instance_admin`).
/// - Each other error keeps its own exit code.
pub async fn fetch(client: &Client, what: &str, fix: &str) -> Result<Me, Error> {
    let response = client
        .send(Method::GET, "/me", None)
        .await
        .map_err(|error| match error.kind() {
            Kind::NotFound => server_too_old(what, fix),
            Kind::MissingAbility | Kind::RoleTooLow => no_product_ability(),
            _ => error,
        })?;
    let mut body = response.json();
    let data = body.get_mut("data").map(Value::take).unwrap_or(Value::Null);
    client.record_version_check(data["server"]["version"].as_str());
    if !data["user"].is_object() || !data["token"].is_object() {
        return Err(Error::new(
            Kind::Unexpected,
            "The answer of GET /api/v1/me has no user and no token.",
            "Check that the URL is a Mothtrap instance. Then report this problem to the administrator.",
        ));
    }
    Ok(Me {
        data,
        server_version: response.server_version,
        date: response.date,
    })
}

/// The major, minor and patch numbers of a version such as `0.7.0`,
/// `v0.7.1` or `0.7.0-beta.1`. The pre-release part does not count, so a
/// beta of v0.7.0 has the routes of v0.7.0.
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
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

/// True when `version` is [`MIN_SERVER_VERSION`] or later. `None` when the
/// CLI cannot read the version.
pub fn is_current(version: &str) -> Option<bool> {
    let minimum = parse_version(MIN_SERVER_VERSION)?;
    parse_version(version).map(|parsed| parsed >= minimum)
}

/// A server feature that a later server version adds. On a server that has
/// the feature, the CLI uses it. On an older server, the CLI keeps the
/// behavior of v0.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    /// `{project}` in the paths takes a slug or `org-slug/project-slug`
    /// (server slice S6).
    ProjectSlugs,
    /// `{issue}` in the paths takes a short id, for example `MOTH-123`
    /// (server slice S6).
    ShortIds,
    /// `PATCH /api/v1/issues/{issue}` takes `assignee_email` (server slice S5).
    AssignByEmail,
    /// The device login: `POST /api/v1/auth/device`, `POST /api/v1/auth/token`
    /// and the approval page `/device` (server slice S10).
    DeviceLogin,
}

impl Feature {
    /// The first server version with the feature.
    pub const fn min_version(self) -> &'static str {
        match self {
            Self::ProjectSlugs | Self::ShortIds | Self::AssignByEmail | Self::DeviceLogin => "v0.8.0",
        }
    }
}

/// True when the server `version` has `feature`.
///
/// The pre-release rule: the pre-release part does not count, as in
/// [`parse_version`]. Thus `0.8.0-beta.1` has the features of v0.8.0, the
/// same rule as for v0.7.0. The server tags a pre-release only after the
/// routes of that version are on its main branch. A version that the CLI
/// cannot read gives false, so the CLI keeps the v0.1 behavior.
pub fn supports(version: &str, feature: Feature) -> bool {
    match (parse_version(version), parse_version(feature.min_version())) {
        (Some(found), Some(minimum)) => found >= minimum,
        _ => false,
    }
}

/// True when the server of `client` has `feature`.
///
/// 1. The `Mothtrap-Version` header of an earlier answer gives the version.
/// 2. Else one `GET /api/v1/me` gives it: the header, or `data.server.version`.
/// 3. A 404 with no header is a server older than v0.7.0. It has no feature.
///
/// The client keeps the result, so a batch asks one time only. Another error
/// with no header, for example a rejected token, stops the command.
///
/// A client with no token gets a 401 on v0.7.0 and later, with the header.
/// For such a client, an HTTP error with no header is a server with no
/// feature. Only a network error stops the command.
pub async fn server_supports(client: &Client, feature: Feature) -> Result<bool, Error> {
    if client.server_version().is_none() && !client.version_checked() {
        match client.send(Method::GET, "/me", None).await {
            Ok(response) => client.record_version_check(response.json()["data"]["server"]["version"].as_str()),
            Err(_) if client.server_version().is_some() => client.record_version_check(None),
            Err(error) if error.kind() == Kind::NotFound => client.record_version_check(None),
            Err(error) if client.is_anonymous() && error.kind() != Kind::Network => client.record_version_check(None),
            Err(error) => return Err(error),
        }
    }
    Ok(client
        .server_version()
        .is_some_and(|version| supports(version, feature)))
}

/// The error of a server that does not have `feature` (exit 33). `what`
/// names the command or the flag, for example `--to <EMAIL>`. `version` is
/// the server version, if the server sent one.
pub fn feature_too_old(what: &str, feature: Feature, version: Option<&str>, fix: &str) -> Error {
    let found = match version {
        Some(version) => format!("The server is Mothtrap {}.", printable(version)),
        None => "The server sends no version.".to_owned(),
    };
    Error::new(
        Kind::ServerTooOld,
        format!(
            "{what} needs Mothtrap server {} or later. {found}",
            feature.min_version()
        ),
        fix,
    )
}

/// The text of a server value on one line.
fn printable(text: &str) -> String {
    text.chars()
        .map(|character| if character.is_control() { ' ' } else { character })
        .collect()
}

/// The error of a server with no `GET /api/v1/me` route (exit 33).
pub fn server_too_old(what: &str, fix: &str) -> Error {
    Error::new(
        Kind::ServerTooOld,
        format!(
            "The server has no GET /api/v1/me route (HTTP 404). {what} needs Mothtrap server {MIN_SERVER_VERSION} or later."
        ),
        fix,
    )
}

/// The error of a token with no product ability (exit 12).
pub fn no_product_ability() -> Error {
    Error::new(
        Kind::MissingAbility,
        "The token has no product ability (HTTP 403). A token with only instance_admin cannot use the REST API.",
        "Use a token with one or more product abilities, for example issues:read. The dashboard page /settings/tokens creates them.",
    )
    .with_code("no_product_ability")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_page_is_under_the_instance_url() {
        assert_eq!(
            token_page("https://errors.example.com/"),
            "https://errors.example.com/settings/tokens"
        );
        assert_eq!(
            token_page("https://example.com/mothtrap"),
            "https://example.com/mothtrap/settings/tokens"
        );
    }

    #[test]
    fn a_version_is_current_from_the_minimum_on() {
        assert_eq!(is_current("0.7.0"), Some(true));
        assert_eq!(is_current("v0.7.0-beta.1"), Some(true));
        assert_eq!(is_current("1.0.0"), Some(true));
        assert_eq!(is_current("0.6.9"), Some(false));
        assert_eq!(is_current("dev"), None);
    }

    #[test]
    fn a_feature_of_v0_8_0_starts_at_its_first_pre_release() {
        for feature in [
            Feature::ProjectSlugs,
            Feature::ShortIds,
            Feature::AssignByEmail,
            Feature::DeviceLogin,
        ] {
            assert_eq!(feature.min_version(), "v0.8.0");
            for version in [
                "0.8.0",
                "v0.8.0",
                "0.8.0-beta.1",
                "0.8.0-rc.2+build.5",
                "0.8.1",
                "0.9",
                "1.0.0",
            ] {
                assert!(supports(version, feature), "{version} must have {feature:?}");
            }
            for version in ["0.7.0", "v0.7.9", "0.7.99-beta.1", "0.6.0", "dev", "", "0.8.0.1"] {
                assert!(!supports(version, feature), "{version} must not have {feature:?}");
            }
        }
    }

    #[test]
    fn the_feature_error_names_the_minimum_and_the_server_version() {
        let error = feature_too_old(
            "--to <EMAIL>",
            Feature::AssignByEmail,
            Some("0.7.0\n"),
            "Give a user id.",
        );
        assert_eq!(error.exit_code(), 33);
        assert_eq!(error.code(), "server_too_old");
        assert_eq!(
            error.message(),
            "--to <EMAIL> needs Mothtrap server v0.8.0 or later. The server is Mothtrap 0.7.0 ."
        );
        let error = feature_too_old("--to <EMAIL>", Feature::AssignByEmail, None, "Give a user id.");
        assert!(
            error.message().ends_with("The server sends no version."),
            "{}",
            error.message()
        );
    }

    #[test]
    fn the_errors_have_their_exit_codes() {
        let old = server_too_old("auth login", "Update the server.");
        assert_eq!(old.exit_code(), 33);
        assert!(old.message().contains(MIN_SERVER_VERSION), "{}", old.message());
        assert_eq!(no_product_ability().exit_code(), 12);
    }
}
