//! The settings of the CLI: the instance URL, the API token and the project.
//!
//! Precedence (section 3.1 of docs/PLAN.md), first match wins:
//!
//! 1. The flag (`--url`, `--token`).
//! 2. The env (`MOTHTRAP_URL`, `MOTHTRAP_TOKEN`, `MOTHTRAP_PROJECT`).
//! 3. `.mothtrap.json` in the current folder or a parent folder. It holds the
//!    URL and the project, never a secret.
//! 4. The user config file `<config dir>/mothtrap/config.toml`, mode 600.
//!
//! The token of the user config file goes only to the URL of that file. Thus a
//! `--url` for another instance never receives the stored token.
//!
//! A cloned repo or a pull request can change `.mothtrap.json`. So a token of
//! the flag or the env goes to a URL of this file only if it is the URL of the
//! user config file. In all other cases the person must give the URL
//! ([`Settings::confirmed_url`]).

use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::Error;

/// The name of the project file.
pub const PROJECT_FILE: &str = ".mothtrap.json";

/// A secret value, for example an API token. `Debug` never shows the value,
/// and the type has no `Display`.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The value. Use it only to build the `Authorization` header or to write
    /// the config file.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// A masked hint of the value, for example `7|••••0001` for an API token.
    /// It keeps the token id before `|`, which `GET /api/v1/me` also shows,
    /// and the last 4 characters of a long secret. It never keeps more.
    pub fn hint(&self) -> String {
        const MASK: &str = "••••";
        let value = self.0.trim();
        let (prefix, secret) = match value.split_once('|') {
            Some((id, rest)) if !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()) => {
                (format!("{id}|"), rest)
            }
            _ => (String::new(), value),
        };
        let characters: Vec<char> = secret.chars().collect();
        if characters.len() < 16 {
            return format!("{prefix}{MASK}");
        }
        let tail: String = characters[characters.len() - 4..].iter().collect();
        format!("{prefix}{MASK}{tail}")
    }
}

/// Clap makes a `Secret` from the `--token` value with this conversion.
impl From<String> for Secret {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Secret([redacted])")
    }
}

/// Where a setting comes from. `auth status` names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Flag,
    Env(&'static str),
    ProjectFile(PathBuf),
    UserFile(PathBuf),
}

impl Source {
    /// The kind of the source: `flag`, `env`, `project_file` or `user_file`.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Flag => "flag",
            Self::Env(_) => "env",
            Self::ProjectFile(_) => "project_file",
            Self::UserFile(_) => "user_file",
        }
    }

    /// The env variable or the file path of the source. A flag has none.
    pub fn origin(&self) -> Option<String> {
        match self {
            Self::Flag => None,
            Self::Env(name) => Some((*name).to_owned()),
            Self::ProjectFile(path) | Self::UserFile(path) => Some(path.display().to_string()),
        }
    }

    /// The source as JSON: `{kind, from}`.
    pub fn to_json(&self) -> Value {
        serde_json::json!({"kind": self.kind(), "from": self.origin()})
    }
}

impl fmt::Display for Source {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Flag => formatter.write_str("flag"),
            Self::Env(name) => write!(formatter, "env {name}"),
            Self::ProjectFile(path) | Self::UserFile(path) => write!(formatter, "file {}", path.display()),
        }
    }
}

/// One resolved value and its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting<T> {
    pub value: T,
    pub source: Source,
}

/// The values of the global flags.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Flags {
    pub url: Option<String>,
    pub token: Option<Secret>,
    pub project: Option<String>,
}

/// The inputs of [`resolve`]. The tests give a fake env and temp folders.
pub struct Lookup<'a> {
    pub flags: Flags,
    /// Reads one env variable.
    pub env: &'a dyn Fn(&str) -> Option<String>,
    /// The folder where the search for `.mothtrap.json` starts.
    pub cwd: Option<PathBuf>,
    /// The path of the user config file.
    pub user_file: Option<PathBuf>,
}

/// The resolved settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    pub url: Option<Setting<String>>,
    pub token: Option<Setting<Secret>>,
    pub project: Option<Setting<String>>,
    /// The URL of the last login, from the user config file.
    pub login_url: Option<String>,
    /// Warnings for stderr, for example a token in `.mothtrap.json`.
    pub warnings: Vec<String>,
}

impl Settings {
    /// The URL, or the "no URL" error (exit 10).
    pub fn require_url(&self) -> Result<&str, Error> {
        self.url
            .as_ref()
            .map(|url| url.value.as_str())
            .ok_or_else(Error::no_url)
    }

    /// The project file that gave the URL, when no person confirmed it: the
    /// URL is not the URL of the login.
    pub fn unconfirmed_file(&self) -> Option<&Path> {
        let url = self.url.as_ref()?;
        match &url.source {
            Source::ProjectFile(path) if self.login_url.as_ref() != Some(&url.value) => Some(path),
            _ => None,
        }
    }

    /// The URL that can get a token of the flag, the env or stdin. A URL that
    /// only the project file gives is an error (exit 10).
    pub fn confirmed_url(&self) -> Result<&str, Error> {
        let url = self.require_url()?;
        match self.unconfirmed_file() {
            Some(path) => Err(Error::url_not_confirmed(url, path)),
            None => Ok(url),
        }
    }

    /// The token, or the "no token" error (exit 10). The stored token belongs
    /// to its URL. For another token, the URL must be confirmed.
    pub fn require_token(&self) -> Result<&Secret, Error> {
        let url = self.require_url()?;
        let token = self.token.as_ref().ok_or_else(|| Error::no_token(url))?;
        if !matches!(token.source, Source::UserFile(_)) {
            self.confirmed_url()?;
        }
        Ok(&token.value)
    }
}

/// Resolves the URL, the token and the project from the flags, the env and the
/// two files.
pub fn resolve(lookup: &Lookup<'_>) -> Result<Settings, Error> {
    let env = |name: &'static str| {
        (lookup.env)(name)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .map(|value| (value, Source::Env(name)))
    };
    let project_file = match &lookup.cwd {
        Some(cwd) => find_project_file(cwd)?,
        None => None,
    };
    let user_file = match &lookup.user_file {
        Some(path) => UserConfig::load(path)?.map(|config| (path.clone(), config)),
        None => None,
    };

    let mut settings = Settings::default();

    let url = flag(lookup.flags.url.as_deref())
        .or_else(|| env("MOTHTRAP_URL"))
        .or_else(|| {
            let file = project_file.as_ref()?;
            Some((file.url.clone()?, Source::ProjectFile(file.path.clone())))
        })
        .or_else(|| {
            let (path, config) = user_file.as_ref()?;
            Some((config.url.clone()?, Source::UserFile(path.clone())))
        });
    settings.url = url.map(|(value, source)| Setting {
        value: normalize_url(&value),
        source,
    });

    settings.login_url = user_file
        .as_ref()
        .and_then(|(_, config)| config.url.as_deref())
        .map(normalize_url);

    let token = lookup
        .flags
        .token
        .clone()
        .filter(|token| !token.expose().trim().is_empty())
        .map(|value| Setting {
            value,
            source: Source::Flag,
        })
        .or_else(|| {
            env("MOTHTRAP_TOKEN").map(|(value, source)| Setting {
                value: Secret::new(value),
                source,
            })
        })
        .or_else(|| {
            // The stored token goes only to the URL that it belongs to.
            let (path, config) = user_file.as_ref()?;
            if settings.url.as_ref()?.value != *settings.login_url.as_ref()? {
                return None;
            }
            Some(Setting {
                value: config.token.clone()?,
                source: Source::UserFile(path.clone()),
            })
        });
    settings.token = token;

    let project = flag(lookup.flags.project.as_deref())
        .or_else(|| env("MOTHTRAP_PROJECT"))
        .or_else(|| {
            let file = project_file.as_ref()?;
            Some((file.project.clone()?, Source::ProjectFile(file.path.clone())))
        });
    settings.project = project.map(|(value, source)| Setting { value, source });

    if let Some(file) = project_file.as_ref().filter(|file| file.has_token) {
        settings.warnings.push(format!(
            "{} has a token. The CLI does not use it. Remove the token from the file, because the file goes into git.",
            file.path.display()
        ));
    }

    Ok(settings)
}

fn flag(value: Option<&str>) -> Option<(String, Source)> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| (value.to_owned(), Source::Flag))
}

/// Removes the spaces and the trailing slashes of a URL.
pub fn normalize_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_owned()
}

/// The path of the user config file on this computer, from the real env.
pub fn user_config_path() -> Option<PathBuf> {
    user_config_path_from(&|name| std::env::var_os(name), cfg!(windows))
}

/// The path of the user config file:
///
/// - Windows: `%APPDATA%\mothtrap\config.toml`.
/// - Other systems: `$XDG_CONFIG_HOME/mothtrap/config.toml`, else
///   `$HOME/.config/mothtrap/config.toml`.
pub fn user_config_path_from(env: &dyn Fn(&str) -> Option<OsString>, windows: bool) -> Option<PathBuf> {
    let absolute = |name: &str| env(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let base = if windows {
        absolute("APPDATA")?
    } else {
        absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|home| home.join(".config")))?
    };
    Some(base.join("mothtrap").join("config.toml"))
}

/// The content of `.mothtrap.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFile {
    pub path: PathBuf,
    pub url: Option<String>,
    pub project: Option<String>,
    /// True when the file has a `token` key. The CLI never reads it.
    pub has_token: bool,
}

/// Finds `.mothtrap.json` in `start` or in the nearest parent folder.
pub fn find_project_file(start: &Path) -> Result<Option<ProjectFile>, Error> {
    let Some(path) = start
        .ancestors()
        .map(|dir| dir.join(PROJECT_FILE))
        .find(|path| path.is_file())
    else {
        return Ok(None);
    };

    let text = fs::read_to_string(&path).map_err(|error| file_error(&path, "read", &error))?;
    let value: Value = serde_json::from_str(&text).map_err(|error| {
        Error::file(
            "config_error",
            format!("{} is not valid JSON ({error}).", path.display()),
            "Correct the file. It holds an object with \"url\" and \"project\".",
        )
    })?;
    let Some(object) = value.as_object() else {
        return Err(Error::file(
            "config_error",
            format!("{} does not hold a JSON object.", path.display()),
            "Correct the file. It holds an object with \"url\" and \"project\".",
        ));
    };

    let text_value = |key: &str| match object.get(key) {
        Some(Value::String(text)) if !text.trim().is_empty() => Some(text.trim().to_owned()),
        Some(Value::Number(number)) => Some(number.to_string()),
        _ => None,
    };
    Ok(Some(ProjectFile {
        url: text_value("url"),
        project: text_value("project"),
        has_token: object.contains_key("token"),
        path,
    }))
}

/// The user config file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserConfig {
    pub url: Option<String>,
    pub token: Option<Secret>,
}

/// The TOML shape of the user config file.
#[derive(Serialize, Deserialize)]
struct UserConfigFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    token: Option<String>,
}

impl UserConfig {
    /// Reads the file. A missing file gives `None`.
    pub fn load(path: &Path) -> Result<Option<Self>, Error> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(file_error(path, "read", &error)),
        };
        // The text of a TOML error quotes the bad line, and that line can hold
        // the token. Thus the message gives only the line number.
        let file: UserConfigFile = toml::from_str(&text).map_err(|error| {
            let line = error
                .span()
                .map(|span| text[..span.start.min(text.len())].lines().count().max(1));
            let place = line.map(|line| format!(" at line {line}")).unwrap_or_default();
            Error::file(
                "config_error",
                format!("{} is not valid TOML{place}.", path.display()),
                "Correct the file, or delete it and store the token again.",
            )
        })?;
        Ok(Some(Self {
            url: file.url.map(|url| normalize_url(&url)).filter(|url| !url.is_empty()),
            token: file.token.filter(|token| !token.trim().is_empty()).map(Secret::new),
        }))
    }

    /// Writes the file with mode 600 on unix. The write goes to a temp file in
    /// the same folder first, then a rename replaces the old file.
    pub fn save(&self, path: &Path) -> Result<(), Error> {
        let dir = path.parent().unwrap_or_else(|| Path::new("."));
        create_private_dir(dir).map_err(|error| file_error(dir, "create", &error))?;

        let file = UserConfigFile {
            url: self.url.clone(),
            token: self.token.as_ref().map(|token| token.expose().to_owned()),
        };
        let text = toml::to_string(&file).map_err(|_| {
            Error::file(
                "config_error",
                "The CLI cannot write the config as TOML.",
                "Report this problem to the Mothtrap CLI project.",
            )
        })?;

        let temp = dir.join(format!(".config.toml.{}.tmp", std::process::id()));
        let written = write_private(&temp, text.as_bytes()).and_then(|()| fs::rename(&temp, path));
        if let Err(error) = written {
            let _ = fs::remove_file(&temp);
            return Err(file_error(path, "write", &error));
        }
        Ok(())
    }
}

fn file_error(path: &Path, verb: &str, error: &io::Error) -> Error {
    Error::file(
        "config_error",
        format!("Cannot {verb} {} ({error}).", path.display()),
        "Check the path and its permissions.",
    )
}

#[cfg(unix)]
fn create_private_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)
}

#[cfg(not(unix))]
fn create_private_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)
}

/// Creates a new file that only the owner can read and write.
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let _ = fs::remove_file(path);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    const TOKEN: &str = "3|fake-token-for-unit-tests";

    struct Fixture {
        dir: tempfile::TempDir,
        env: HashMap<&'static str, String>,
        flags: Flags,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                dir: tempfile::tempdir().expect("a temp dir"),
                env: HashMap::new(),
                flags: Flags::default(),
            }
        }

        fn user_file(&self) -> PathBuf {
            self.dir.path().join("config").join("mothtrap").join("config.toml")
        }

        fn repo(&self) -> PathBuf {
            self.dir.path().join("repo")
        }

        fn write_user_file(&self, text: &str) {
            let path = self.user_file();
            fs::create_dir_all(path.parent().expect("a parent")).expect("the config dir");
            fs::write(path, text).expect("write the user file");
        }

        fn write_project_file(&self, text: &str) {
            fs::create_dir_all(self.repo()).expect("the repo dir");
            fs::write(self.repo().join(PROJECT_FILE), text).expect("write the project file");
        }

        fn resolve(&self) -> Settings {
            let env = |name: &str| self.env.get(name).cloned();
            resolve(&Lookup {
                flags: self.flags.clone(),
                env: &env,
                cwd: Some(self.repo()),
                user_file: Some(self.user_file()),
            })
            .expect("the settings resolve")
        }
    }

    fn url_of(settings: &Settings) -> (&str, &Source) {
        let url = settings.url.as_ref().expect("a URL");
        (url.value.as_str(), &url.source)
    }

    #[test]
    fn the_flag_wins_over_every_other_source() {
        let mut fixture = Fixture::new();
        fixture.write_user_file("url = \"https://user.example\"\n");
        fixture.write_project_file(r#"{"url": "https://project.example"}"#);
        fixture.env.insert("MOTHTRAP_URL", "https://env.example".to_owned());
        fixture.flags.url = Some("https://flag.example/".to_owned());

        let settings = fixture.resolve();

        assert_eq!(url_of(&settings), ("https://flag.example", &Source::Flag));
    }

    #[test]
    fn the_env_wins_over_the_files() {
        let mut fixture = Fixture::new();
        fixture.write_user_file("url = \"https://user.example\"\n");
        fixture.write_project_file(r#"{"url": "https://project.example"}"#);
        fixture.env.insert("MOTHTRAP_URL", "https://env.example".to_owned());

        let settings = fixture.resolve();

        assert_eq!(url_of(&settings), ("https://env.example", &Source::Env("MOTHTRAP_URL")));
    }

    #[test]
    fn the_project_file_wins_over_the_user_file() {
        let fixture = Fixture::new();
        fixture.write_user_file("url = \"https://user.example\"\n");
        fixture.write_project_file(r#"{"url": "https://project.example", "project": 12}"#);

        let settings = fixture.resolve();

        let path = fixture.repo().join(PROJECT_FILE);
        assert_eq!(
            url_of(&settings),
            ("https://project.example", &Source::ProjectFile(path))
        );
        assert_eq!(settings.project.expect("a project").value, "12");
    }

    #[test]
    fn the_user_file_is_the_last_source() {
        let fixture = Fixture::new();
        fixture.write_user_file(&format!("url = \"https://user.example/\"\ntoken = \"{TOKEN}\"\n"));

        let settings = fixture.resolve();

        assert_eq!(
            url_of(&settings),
            ("https://user.example", &Source::UserFile(fixture.user_file()))
        );
        assert_eq!(settings.token.expect("a token").value.expose(), TOKEN);
    }

    #[test]
    fn an_empty_env_value_counts_as_not_set() {
        let mut fixture = Fixture::new();
        fixture.write_user_file("url = \"https://user.example\"\n");
        fixture.env.insert("MOTHTRAP_URL", "  ".to_owned());

        let settings = fixture.resolve();

        assert_eq!(url_of(&settings).0, "https://user.example");
    }

    #[test]
    fn the_token_flag_wins_over_the_env() {
        let mut fixture = Fixture::new();
        fixture.env.insert("MOTHTRAP_URL", "https://env.example".to_owned());
        fixture.env.insert("MOTHTRAP_TOKEN", "1|fromtheenv".to_owned());
        fixture.flags.token = Some(Secret::new("2|fromtheflag"));

        let token = fixture.resolve().token.expect("a token");

        assert_eq!(token.value.expose(), "2|fromtheflag");
        assert_eq!(token.source, Source::Flag);
    }

    #[test]
    fn the_stored_token_goes_only_to_its_own_url() {
        let mut fixture = Fixture::new();
        fixture.write_user_file(&format!("url = \"https://user.example\"\ntoken = \"{TOKEN}\"\n"));
        fixture.flags.url = Some("https://other.example".to_owned());

        let settings = fixture.resolve();

        assert_eq!(settings.token, None);
        assert_eq!(settings.require_token().expect_err("no token").exit_code(), 10);
    }

    #[test]
    fn the_stored_token_works_with_the_same_url_from_the_env() {
        let mut fixture = Fixture::new();
        fixture.write_user_file(&format!("url = \"https://user.example\"\ntoken = \"{TOKEN}\"\n"));
        fixture.env.insert("MOTHTRAP_URL", "https://user.example/".to_owned());

        let settings = fixture.resolve();

        assert_eq!(
            settings.token.expect("a token").source,
            Source::UserFile(fixture.user_file())
        );
    }

    #[test]
    fn the_project_file_is_found_in_a_parent_folder() {
        let fixture = Fixture::new();
        fixture.write_project_file(r#"{"project": "shop"}"#);
        let nested = fixture.repo().join("a").join("b");
        fs::create_dir_all(&nested).expect("a nested dir");

        let file = find_project_file(&nested).expect("no error").expect("a file");

        assert_eq!(file.project.as_deref(), Some("shop"));
        assert_eq!(file.path, fixture.repo().join(PROJECT_FILE));
    }

    #[test]
    fn a_token_in_the_project_file_is_never_used() {
        let mut fixture = Fixture::new();
        fixture.write_project_file(&format!(r#"{{"url": "https://project.example", "token": "{TOKEN}"}}"#));
        fixture.env.insert("MOTHTRAP_PROJECT", "shop".to_owned());

        let settings = fixture.resolve();

        assert_eq!(settings.token, None);
        assert_eq!(settings.warnings.len(), 1);
        assert!(!settings.warnings[0].contains(TOKEN));
    }

    #[test]
    fn a_bad_toml_file_is_a_file_error_with_no_token_in_the_text() {
        let fixture = Fixture::new();
        fixture.write_user_file(&format!("url = \"https://user.example\"\ntoken = {TOKEN}\n"));
        let env = |_: &str| None;

        let error = resolve(&Lookup {
            flags: Flags::default(),
            env: &env,
            cwd: None,
            user_file: Some(fixture.user_file()),
        })
        .expect_err("bad TOML");

        assert_eq!(error.exit_code(), 40);
        assert!(error.message().contains("line 2"), "{}", error.message());
        assert!(!error.message().contains("fake-token"), "{}", error.message());
    }

    #[test]
    fn save_and_load_give_the_same_config() {
        let fixture = Fixture::new();
        let config = UserConfig {
            url: Some("https://user.example".to_owned()),
            token: Some(Secret::new(TOKEN)),
        };

        config.save(&fixture.user_file()).expect("save");

        assert_eq!(UserConfig::load(&fixture.user_file()).expect("load"), Some(config));
    }

    #[cfg(unix)]
    #[test]
    fn the_saved_file_has_mode_600_and_the_folder_mode_700() {
        use std::os::unix::fs::PermissionsExt;

        let fixture = Fixture::new();
        let path = fixture.user_file();
        // An old file that others can read gets the private mode after the save.
        fixture.write_user_file("url = \"https://old.example\"\n");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("chmod");
        let config = UserConfig {
            url: Some("https://user.example".to_owned()),
            token: Some(Secret::new(TOKEN)),
        };

        config.save(&path).expect("save");

        let mode = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{mode:o}");

        let new_dir = fixture.dir.path().join("fresh").join("mothtrap");
        config.save(&new_dir.join("config.toml")).expect("save in a new folder");
        let dir_mode = fs::metadata(&new_dir).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700, "{dir_mode:o}");
    }

    #[test]
    fn the_hint_of_a_secret_keeps_the_token_id_and_the_last_4_characters() {
        assert_eq!(Secret::new(TOKEN).hint(), "3|••••ests");
        assert_eq!(Secret::new("12|short").hint(), "12|••••");
        assert_eq!(Secret::new("abcdefghijklmnopqrstuvwxyz").hint(), "••••wxyz");
        assert_eq!(Secret::new("a|bcdefghijklmnopqrstuvwxyz").hint(), "••••wxyz");
        assert!(!Secret::new(TOKEN).hint().contains("fake"));
    }

    #[test]
    fn the_debug_text_of_a_secret_hides_the_value() {
        let text = format!("{:?}", Secret::new(TOKEN));

        assert!(!text.contains("fake-token"), "{text}");
    }

    #[cfg(unix)]
    #[test]
    fn the_user_config_path_follows_the_platform_rules() {
        let env = |name: &str| match name {
            "HOME" => Some(OsString::from("/home/ana")),
            "APPDATA" => Some(OsString::from(r"C:\Users\ana\AppData\Roaming")),
            _ => None,
        };
        let with_xdg = |name: &str| match name {
            "XDG_CONFIG_HOME" => Some(OsString::from("/xdg")),
            _ => env(name),
        };

        assert_eq!(
            user_config_path_from(&env, false),
            Some(PathBuf::from("/home/ana/.config/mothtrap/config.toml"))
        );
        assert_eq!(
            user_config_path_from(&with_xdg, false),
            Some(PathBuf::from("/xdg/mothtrap/config.toml"))
        );
        assert_eq!(user_config_path_from(&|_| None, false), None);
    }
}
