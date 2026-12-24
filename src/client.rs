//! The HTTP client of the Mothtrap REST API (`/api/v1`).
//!
//! - TLS is rustls with the ring provider and the OS trust store, the same
//!   choice as the server.
//! - The proxy comes from `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY` and `NO_PROXY`.
//! - A `429` waits for `Retry-After`, at most 3 tries in total.
//! - The client does not follow redirects. A redirect can drop the token or
//!   send it to a host that the user did not name.

use std::collections::HashSet;
use std::error::Error as _;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use reqwest::header::{ACCEPT, CONTENT_TYPE, DATE, HeaderMap, RETRY_AFTER};
use reqwest::multipart::Form;
use reqwest::{Method, RequestBuilder, StatusCode, Url};
use serde_json::{Value, json};

use crate::config::Secret;
use crate::error::{Error, Kind};
use crate::output::Messages;

/// The `User-Agent` of each request.
pub const USER_AGENT: &str = concat!("mothtrap-cli/", env!("CARGO_PKG_VERSION"));

/// The header with the server version. Server v0.7.0 adds it. An older server
/// does not send it.
pub const VERSION_HEADER: &str = "mothtrap-version";

/// The code of the error for an answer that is not a list page.
pub const NOT_A_LIST: &str = "not_a_list";

/// The prefix of each REST route.
pub const API_PREFIX: &str = "/api/v1";

/// The rules for a `429` answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// The tries in total, the first try included.
    pub max_tries: u32,
    /// A longer `Retry-After` stops at once with exit 32.
    pub max_wait: Duration,
    /// The wait when the server sends no `Retry-After`.
    pub default_wait: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_tries: 3,
            max_wait: Duration::from_secs(60),
            default_wait: Duration::from_secs(1),
        }
    }
}

/// A success answer (`2xx`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
    /// The `Mothtrap-Version` header, if the server sent it.
    pub server_version: Option<String>,
    /// The `Date` header, if the server sent it.
    pub date: Option<String>,
}

impl Response {
    /// The body as JSON. An empty body gives null. A body that is not JSON
    /// gives a string.
    pub fn json(&self) -> Value {
        if self.body.iter().all(u8::is_ascii_whitespace) {
            return Value::Null;
        }
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&self.body).into_owned()))
    }
}

/// The client of one instance, with one token.
#[derive(Debug)]
pub struct Client {
    http: reqwest::Client,
    base: String,
    /// The API token. `None` for the routes with no token, for example the
    /// device login.
    token: Option<Secret>,
    retry: RetryPolicy,
    messages: Messages,
    server_version: OnceLock<String>,
    /// True after a `GET /api/v1/me` answer. Then a missing version means a
    /// server that sends no version, and the CLI does not ask again.
    version_checked: AtomicBool,
}

impl Client {
    /// A client for the instance at `url`, for example `https://errors.example.com`.
    pub fn new(url: &str, token: Secret, messages: Messages) -> Result<Self, Error> {
        let base = base_url(url)?;
        let http = http_client()?;
        Ok(Self {
            http,
            base,
            token: Some(token),
            retry: RetryPolicy::default(),
            messages,
            server_version: OnceLock::new(),
            version_checked: AtomicBool::new(false),
        })
    }

    /// A client with no token, for the routes that need no token: the device
    /// login of server v0.8.0, and the version check before it.
    pub fn anonymous(url: &str, messages: Messages) -> Result<Self, Error> {
        let base = base_url(url)?;
        let http = http_client()?;
        Ok(Self {
            http,
            base,
            token: None,
            retry: RetryPolicy::default(),
            messages,
            server_version: OnceLock::new(),
            version_checked: AtomicBool::new(false),
        })
    }

    /// True when the client has no token.
    pub fn is_anonymous(&self) -> bool {
        self.token.is_none()
    }

    /// Replaces the retry rules.
    #[must_use]
    pub fn with_retry(mut self, retry: RetryPolicy) -> Self {
        self.retry = retry;
        self
    }

    /// The first `Mothtrap-Version` header that the server sent, if any.
    pub fn server_version(&self) -> Option<&str> {
        self.server_version.get().map(String::as_str)
    }

    /// Records the result of a version check with `GET /api/v1/me`.
    /// `version` is the version in the answer body, for a server that sent
    /// no header. A header that came first stays.
    pub fn record_version_check(&self, version: Option<&str>) {
        if let Some(version) = version {
            let _ = self.server_version.set(version.to_owned());
        }
        self.version_checked.store(true, Ordering::Relaxed);
    }

    /// True after [`Client::record_version_check`].
    pub fn version_checked(&self) -> bool {
        self.version_checked.load(Ordering::Relaxed)
    }

    /// Sends one request to `path` under `/api/v1`. `path` can have a query.
    /// A non-success status gives the error of [`Error::from_status`].
    pub async fn send(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Response, Error> {
        let path = api_path(path)?;
        let url = self.url(&path)?;
        self.send_url(method, url, &path, body, false).await
    }

    /// Sends one request to `path` under `/api/v1`, as [`Client::send`]
    /// does, but each status is a success, except a `429` after the retries.
    /// The caller reads the status, for example the OAuth error of a `400`.
    pub async fn send_any(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Response, Error> {
        let path = api_path(path)?;
        let url = self.url(&path)?;
        self.send_url(method, url, &path, body, true).await
    }

    /// The cursor pages of a list route, for example `/projects/1/issues?status=all`.
    pub fn pages(&self, path: &str) -> Result<Pages<'_>, Error> {
        let path = api_path(path)?;
        let url = self.url(&path)?;
        Ok(Pages {
            client: self,
            url,
            path,
            cursor: None,
            seen: HashSet::new(),
            done: false,
        })
    }

    fn url(&self, path: &str) -> Result<Url, Error> {
        Url::parse(&format!("{}{API_PREFIX}{path}", self.base)).map_err(|error| {
            Error::usage(
                "invalid_path",
                format!("The path {path} does not make a valid URL ({error})."),
                "Give a path such as /projects or /issues/42.",
            )
        })
    }

    async fn send_url(
        &self,
        method: Method,
        url: Url,
        path: &str,
        body: Option<&Value>,
        any_status: bool,
    ) -> Result<Response, Error> {
        let body = body.map(|value| value.to_string().into_bytes());
        self.send_with(method, url, path, any_status, async |request: RequestBuilder| {
            Ok(match &body {
                Some(body) => request.header(CONTENT_TYPE, "application/json").body(body.clone()),
                None => request,
            })
        })
        .await
    }

    /// Sends a `multipart/form-data` POST to `path` under `/api/v1`. `form`
    /// makes a new form for each try, because a form that streams files from
    /// the disk cannot be sent two times.
    pub async fn send_form(&self, path: &str, form: impl AsyncFn() -> Result<Form, Error>) -> Result<Response, Error> {
        let path = api_path(path)?;
        let url = self.url(&path)?;
        self.send_with(Method::POST, url, &path, false, async |request: RequestBuilder| {
            Ok(request.multipart(form().await?))
        })
        .await
    }

    /// Sends one request, and again after a `429`. `prepare` adds the body
    /// to the request of each try. With `any_status`, a status that is not a
    /// success also gives a [`Response`].
    async fn send_with(
        &self,
        method: Method,
        url: Url,
        path: &str,
        any_status: bool,
        prepare: impl AsyncFn(RequestBuilder) -> Result<RequestBuilder, Error>,
    ) -> Result<Response, Error> {
        let mut tries = 0;
        loop {
            tries += 1;
            let mut request = self
                .http
                .request(method.clone(), url.clone())
                .header(ACCEPT, "application/json");
            if let Some(token) = &self.token {
                request = request.bearer_auth(token.expose());
            }
            let request = prepare(request).await?;
            self.messages.detail(&format!("> {method} {url}"));
            if self.token.is_some() {
                self.messages.detail("> authorization: Bearer [redacted]");
            }

            let response = request
                .send()
                .await
                .map_err(|error| network_error(&self.base, &error))?;
            let status = response.status();
            let server_version = header_text(response.headers(), VERSION_HEADER);
            let date = header_text(response.headers(), DATE.as_str());
            if let Some(version) = &server_version {
                let _ = self.server_version.set(version.clone());
            }
            self.messages.detail(&match &server_version {
                Some(version) => format!("< {status}, Mothtrap-Version {version}"),
                None => format!("< {status}, no Mothtrap-Version header"),
            });

            if status == StatusCode::TOO_MANY_REQUESTS {
                let wait = retry_after(response.headers()).unwrap_or(self.retry.default_wait);
                if tries >= self.retry.max_tries || wait > self.retry.max_wait {
                    return Err(Error::rate_limited(tries, Some(wait)));
                }
                self.messages.info(&format!(
                    "The server rate limit is active. The CLI waits {} s, then sends try {} of {}.",
                    wait.as_secs(),
                    tries + 1,
                    self.retry.max_tries
                ));
                tokio::time::sleep(wait).await;
                continue;
            }

            let bytes = response
                .bytes()
                .await
                .map_err(|error| network_error(&self.base, &error))?;
            if !status.is_success() && !any_status {
                return Err(Error::from_status(status.as_u16(), path, &bytes));
            }
            return Ok(Response {
                status: status.as_u16(),
                body: bytes.to_vec(),
                server_version,
                date,
            });
        }
    }
}

/// The answer of [`probe`], with any status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    pub status: u16,
    pub body: Vec<u8>,
    /// The `Mothtrap-Version` header, if the server sent it.
    pub server_version: Option<String>,
    /// The `Date` header, if the server sent it.
    pub date: Option<String>,
}

/// Sends one `GET` with no token to `path` on the instance at `url`, for
/// example `/healthz`. Each status is a success. Only a network failure is an
/// error. `doctor` uses it before it has a token, and for the routes outside
/// `/api/v1`.
pub async fn probe(url: &str, path: &str, messages: Messages) -> Result<Probe, Error> {
    let base = base_url(url)?;
    let target = Url::parse(&format!("{base}{path}")).map_err(|error| {
        Error::usage(
            "invalid_url",
            format!("The path {path} does not make a valid URL ({error})."),
            "Give the address of the instance, for example https://errors.example.com.",
        )
    })?;
    let http = http_client()?;
    messages.detail(&format!("> GET {target}"));
    let response = http
        .get(target)
        .header(ACCEPT, "application/json")
        .send()
        .await
        .map_err(|error| network_error(&base, &error))?;
    let status = response.status().as_u16();
    let server_version = header_text(response.headers(), VERSION_HEADER);
    let date = header_text(response.headers(), DATE.as_str());
    messages.detail(&format!("< {status}"));
    let body = response
        .bytes()
        .await
        .map_err(|error| network_error(&base, &error))?
        .to_vec();
    Ok(Probe {
        status,
        body,
        server_version,
        date,
    })
}

/// The HTTP client of each request: the `User-Agent`, the timeouts, and no
/// redirects.
fn http_client() -> Result<reqwest::Client, Error> {
    install_crypto_provider();
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| {
            Error::new(
                Kind::Unexpected,
                format!("The CLI cannot start its HTTP client ({}).", error_chain(&error)),
                "Report this problem to the Mothtrap CLI project.",
            )
        })
}

/// One page of a list route: `{data: [...], meta: {next_cursor, ...}}`.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub items: Vec<Value>,
    pub meta: Value,
    pub next_cursor: Option<String>,
}

/// The pages of a list route. Each call to [`Pages::next`] sends one request
/// with the cursor of the page before.
#[derive(Debug)]
pub struct Pages<'a> {
    client: &'a Client,
    url: Url,
    path: String,
    cursor: Option<String>,
    seen: HashSet<String>,
    done: bool,
}

impl Pages<'_> {
    /// Starts at `cursor`, the `next_cursor` of an earlier page. `None` starts
    /// at the first page.
    #[must_use]
    pub fn starting_at(mut self, cursor: Option<&str>) -> Self {
        self.cursor = cursor.map(str::to_owned);
        self
    }

    /// The next page, or `None` after the last page.
    pub async fn next(&mut self) -> Result<Option<Page>, Error> {
        if self.done {
            return Ok(None);
        }
        let mut url = self.url.clone();
        if let Some(cursor) = &self.cursor {
            set_query(&mut url, "cursor", cursor);
        }
        let response = self.client.send_url(Method::GET, url, &self.path, None, false).await?;
        let mut body = response.json();
        let Some(items) = body.get_mut("data").and_then(Value::as_array_mut).map(std::mem::take) else {
            return Err(Error::new(
                Kind::Unexpected,
                format!(
                    "The answer of {} is not a list page with \"data\" and \"meta\".",
                    self.path
                ),
                "Check that --url is a Mothtrap instance. Then report this problem to the administrator.",
            )
            .with_code(NOT_A_LIST));
        };
        let meta = body.get_mut("meta").map(Value::take).unwrap_or(Value::Null);
        let next_cursor = meta
            .get("next_cursor")
            .and_then(Value::as_str)
            .filter(|cursor| !cursor.is_empty())
            .map(str::to_owned);

        match &next_cursor {
            Some(cursor) if !self.seen.insert(cursor.clone()) => {
                return Err(Error::new(
                    Kind::Unexpected,
                    format!("The server sent the same cursor two times for {}.", self.path),
                    "Report this problem to the administrator of the instance.",
                ));
            }
            Some(cursor) => self.cursor = Some(cursor.clone()),
            None => self.done = true,
        }
        Ok(Some(Page {
            items,
            meta,
            next_cursor,
        }))
    }

    /// All the items of all the pages, as `{data: [...], meta: <meta of the last page>}`.
    pub async fn collect(mut self) -> Result<Value, Error> {
        let mut items = Vec::new();
        let mut meta = Value::Null;
        while let Some(page) = self.next().await? {
            items.extend(page.items);
            meta = page.meta;
        }
        Ok(json!({"data": items, "meta": meta}))
    }
}

/// Installs ring as the process TLS provider, as the server does
/// (laravel-rust-core `tls.rs`). reqwest has no provider of its own here,
/// because the aws-lc C build makes the cross builds slow and fragile.
#[expect(
    deprecated,
    reason = "rustls 0.23.48 deprecates the ring provider for its lack of post-quantum key exchange. The server makes the same choice."
)]
fn install_crypto_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        // A parallel install can win the race. Its provider is the same.
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}

/// The API path for a user path: `/projects`, `projects` and
/// `/api/v1/projects` all give `/projects`. A full URL is an error, so the
/// token never goes to another host.
pub fn api_path(input: &str) -> Result<String, Error> {
    let input = input.trim();
    if input.contains("://") || input.starts_with("//") {
        return Err(Error::usage(
            "invalid_path",
            format!("{input} is a full URL. The api command takes a path under /api/v1."),
            "Give only the path, for example /projects. Set the instance with --url.",
        ));
    }
    let path = input.strip_prefix('/').unwrap_or(input);
    let path = match path.strip_prefix(&API_PREFIX[1..]) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') || rest.starts_with('?') => rest,
        _ => path,
    };
    let path = path.strip_prefix('/').unwrap_or(path);
    if path.is_empty() || path.starts_with('?') {
        return Err(Error::usage(
            "invalid_path",
            "The path is empty.",
            "Give a path under /api/v1, for example /projects.",
        ));
    }
    Ok(format!("/{path}"))
}

/// The path with a query of `pairs` in the form encoding. No pairs gives the
/// path as it is. A key can repeat, for example `level[]`.
pub fn with_query(path: &str, pairs: &[(&str, &str)]) -> String {
    if pairs.is_empty() {
        return path.to_owned();
    }
    let query: Vec<String> = pairs
        .iter()
        .map(|(key, value)| format!("{}={}", form_encode(key), form_encode(value)))
        .collect();
    format!("{path}?{}", query.join("&"))
}

/// The `application/x-www-form-urlencoded` form of a text: a space is `+`,
/// and each byte other than a letter, a digit or `*-._` is `%XX`.
fn form_encode(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => encoded.push(char::from(byte)),
            b' ' => encoded.push('+'),
            other => {
                encoded.push('%');
                encoded.push(char::from(HEX[usize::from(other >> 4)]));
                encoded.push(char::from(HEX[usize::from(other & 0x0F)]));
            }
        }
    }
    encoded
}

/// The text as one path segment: each byte other than a letter, a digit or
/// `-._~` is `%XX`. Thus `shop@1.0+b/7` gives `shop%401.0%2Bb%2F7`. A segment
/// of `.` or `..` is encoded too, so the URL parser does not remove it.
pub fn path_segment(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    if text == "." || text == ".." {
        return "%2E".repeat(text.len());
    }
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => encoded.push(char::from(byte)),
            other => {
                encoded.push('%');
                encoded.push(char::from(HEX[usize::from(other >> 4)]));
                encoded.push(char::from(HEX[usize::from(other & 0x0F)]));
            }
        }
    }
    encoded
}

/// Checks the instance URL and removes the trailing slash.
pub fn base_url(url: &str) -> Result<String, Error> {
    let invalid = |reason: &str| {
        Error::usage(
            "invalid_url",
            format!("The Mothtrap URL {url} is not valid: {reason}."),
            "Give the address of the instance, for example https://errors.example.com.",
        )
    };
    let parsed = Url::parse(url.trim()).map_err(|error| invalid(&error.to_string()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(invalid("the scheme is not http or https"));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(invalid("it has a query or a fragment"));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(invalid("it has a user name or a password"));
    }
    Ok(parsed.as_str().trim_end_matches('/').to_owned())
}

/// True when `base` uses http to a host that is not this computer. Then the
/// token goes over the network as plain text.
pub fn is_plain_http_remote(base: &str) -> bool {
    let Ok(url) = Url::parse(base) else {
        return false;
    };
    if url.scheme() != "http" {
        return false;
    }
    let host = url.host_str().unwrap_or_default().trim_matches(['[', ']']);
    if host == "localhost" || host.ends_with(".localhost") {
        return false;
    }
    host.parse::<std::net::IpAddr>().map_or(true, |ip| !ip.is_loopback())
}

/// Replaces the value of `key` in the query of `url`.
fn set_query(url: &mut Url, key: &str, value: &str) {
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(name, _)| name != key)
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .collect();
    url.query_pairs_mut().clear().extend_pairs(kept).append_pair(key, value);
}

fn header_text(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)?
        .to_str()
        .ok()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// The `Retry-After` header in seconds. The CLI does not read the date form.
fn retry_after(headers: &HeaderMap) -> Option<Duration> {
    header_text(headers, RETRY_AFTER.as_str())?
        .parse::<u64>()
        .ok()
        .map(Duration::from_secs)
}

/// The fix of a request with no answer.
const NETWORK_FIX: &str = "Check that the instance runs. Then check --url, the network, the TLS certificate and the proxy settings (HTTPS_PROXY).";

/// The command that checks the URL and the server.
const DOCTOR_COMMAND: &str = "mothtrap doctor";

fn network_error(base: &str, error: &reqwest::Error) -> Error {
    let cause = root_cause(error);
    if error.is_timeout() {
        Error::new(
            Kind::Network,
            format!("The request to {base} timed out: {cause}."),
            NETWORK_FIX,
        )
        .with_code("timeout")
        .with_next(DOCTOR_COMMAND)
    } else {
        Error::new(Kind::Network, format!("Cannot reach {base}: {cause}."), NETWORK_FIX).with_next(DOCTOR_COMMAND)
    }
}

/// The text of the last source of an error, for example "Connection refused
/// (os error 111)". The texts before it only repeat the URL.
fn root_cause(error: &reqwest::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text = cause.to_string();
        source = cause.source();
    }
    text
}

/// The text of an error and of its sources, for example "error sending
/// request: client error (Connect): Connection refused".
fn error_chain(error: &reqwest::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        let cause_text = cause.to_string();
        if !text.contains(&cause_text) {
            text.push_str(": ");
            text.push_str(&cause_text);
        }
        source = cause.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_path_accepts_the_short_and_the_long_forms() {
        for input in [
            "/projects",
            "projects",
            "/api/v1/projects",
            "api/v1/projects",
            " /projects ",
        ] {
            assert_eq!(api_path(input).expect("a path"), "/projects", "{input}");
        }
        assert_eq!(
            api_path("/projects?per_page=5").expect("a path"),
            "/projects?per_page=5"
        );
        assert_eq!(api_path("/api/v1x").expect("a path"), "/api/v1x");
    }

    #[test]
    fn api_path_refuses_a_full_url_and_an_empty_path() {
        for input in [
            "https://evil.example/api/v1/projects",
            "//evil.example/x",
            "",
            "/",
            "/api/v1",
            "?a=1",
        ] {
            assert_eq!(api_path(input).expect_err("an error").exit_code(), 2, "{input:?}");
        }
    }

    #[test]
    fn base_url_needs_http_or_https_with_no_credentials() {
        assert_eq!(
            base_url("https://errors.example.com/").expect("valid"),
            "https://errors.example.com"
        );
        assert_eq!(
            base_url("http://localhost:8080").expect("valid"),
            "http://localhost:8080"
        );
        assert_eq!(
            base_url("https://example.com/mothtrap/").expect("valid"),
            "https://example.com/mothtrap"
        );
        for url in [
            "ftp://example.com",
            "example.com",
            "https://user:pass@example.com",
            "https://x.example/?a=1",
        ] {
            assert_eq!(base_url(url).expect_err("invalid").exit_code(), 2, "{url}");
        }
    }

    #[test]
    fn only_http_to_another_computer_is_plain_http_remote() {
        assert!(is_plain_http_remote("http://errors.example.com"));
        assert!(is_plain_http_remote("http://10.0.0.5:8080"));
        assert!(!is_plain_http_remote("https://errors.example.com"));
        assert!(!is_plain_http_remote("http://localhost:8080"));
        assert!(!is_plain_http_remote("http://127.0.0.1:8080"));
        assert!(!is_plain_http_remote("http://[::1]:8080"));
    }

    #[test]
    fn set_query_replaces_the_cursor() {
        let mut url = Url::parse("https://x.example/api/v1/issues?status=all&cursor=old").expect("a URL");

        set_query(&mut url, "cursor", "new");

        assert_eq!(url.query(), Some("status=all&cursor=new"));
    }

    #[test]
    fn with_query_encodes_each_pair_as_a_form() {
        assert_eq!(with_query("/issues/1", &[]), "/issues/1");
        assert_eq!(
            with_query(
                "/x",
                &[
                    ("level[]", "error"),
                    ("query", "card declined & more"),
                    ("tag", "a:b/é")
                ]
            ),
            "/x?level%5B%5D=error&query=card+declined+%26+more&tag=a%3Ab%2F%C3%A9"
        );
    }

    #[test]
    fn path_segment_encodes_each_reserved_byte() {
        assert_eq!(path_segment("shop@1.0.0+build/7"), "shop%401.0.0%2Bbuild%2F7");
        assert_eq!(path_segment("release candidate"), "release%20candidate");
        assert_eq!(path_segment("v1.2.3-rc_1~x"), "v1.2.3-rc_1~x");
        assert_eq!(path_segment("a?b#c%d"), "a%3Fb%23c%25d");
        assert_eq!(path_segment(".."), "%2E%2E");
        assert_eq!(path_segment("."), "%2E");
        assert_eq!(path_segment("é"), "%C3%A9");
    }

    #[test]
    fn retry_after_reads_seconds_only() {
        let mut headers = HeaderMap::new();
        headers.insert(RETRY_AFTER, "7".parse().expect("a header value"));
        assert_eq!(retry_after(&headers), Some(Duration::from_secs(7)));

        headers.insert(
            RETRY_AFTER,
            "Wed, 21 Oct 2026 07:28:00 GMT".parse().expect("a header value"),
        );
        assert_eq!(retry_after(&headers), None);
    }

    #[test]
    fn the_response_body_becomes_json_null_or_text() {
        let response = |body: &str| Response {
            status: 200,
            body: body.as_bytes().to_vec(),
            server_version: None,
            date: None,
        };

        assert_eq!(response(r#"{"a":1}"#).json(), json!({"a": 1}));
        assert_eq!(response("").json(), Value::Null);
        assert_eq!(response("plain").json(), json!("plain"));
    }

    #[test]
    fn the_debug_text_of_a_client_hides_the_token() {
        let client = Client::new(
            "https://errors.example.com",
            Secret::new("9|hidden-token-value"),
            Messages::default(),
        )
        .expect("a client");

        let text = format!("{client:?}");

        assert!(!text.contains("hidden-token"), "{text}");
    }
}
