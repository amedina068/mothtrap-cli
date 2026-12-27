//! The commit and the repository of a deploy.
//!
//! Each value comes from the first source that has it:
//!
//! 1. The flag (`--commit`, `--repository`). The CLI sends it as it is.
//! 2. The CI env, for example `GITHUB_SHA` and `GITHUB_REPOSITORY`.
//! 3. git: `git rev-parse HEAD`, and `owner/name` from the URL of the
//!    `origin` remote.
//!
//! A value from the env or from git must obey the rules of the server. Else
//! the CLI writes a warning and does not send it. When git is not installed,
//! or the folder is not in a repository, git gives nothing.

use std::process::{Command, Stdio};

/// The env variables with the commit SHA, in the order that the CLI reads
/// them: GitHub Actions, GitLab CI, Bitbucket Pipelines and `CircleCI`.
const SHA_VARS: &[&str] = &["GITHUB_SHA", "CI_COMMIT_SHA", "BITBUCKET_COMMIT", "CIRCLE_SHA1"];

/// The env variables with the repository as `owner/name`, in order.
const REPOSITORY_VARS: &[&str] = &["GITHUB_REPOSITORY", "CI_PROJECT_PATH", "BITBUCKET_REPO_FULL_NAME"];

/// The source name of the two `CircleCI` variables of the repository.
const CIRCLE_REPOSITORY: &str = "CIRCLE_PROJECT_USERNAME/CIRCLE_PROJECT_REPONAME";

/// Where a value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Flag,
    /// The name of the env variable.
    Env(&'static str),
    Git,
}

impl Source {
    /// The name in `data.sources`: `flag`, the env variable, or `git`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Flag => "flag",
            Self::Env(name) => name,
            Self::Git => "git",
        }
    }
}

/// A value and its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub value: String,
    pub source: Source,
}

/// The commit and the repository that the CLI found, and the warnings for
/// the values that it does not send.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Detected {
    pub sha: Option<Found>,
    pub repository: Option<Found>,
    pub warnings: Vec<String>,
}

/// The answers of git in the current folder.
pub trait Git {
    /// The output of `git rev-parse HEAD`.
    fn head(&self) -> Option<String>;
    /// The output of `git remote get-url origin`.
    fn origin(&self) -> Option<String>;
}

/// The `git` program of the computer.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemGit;

impl Git for SystemGit {
    fn head(&self) -> Option<String> {
        run_git(&["rev-parse", "HEAD"])
    }

    fn origin(&self) -> Option<String> {
        run_git(&["remote", "get-url", "origin"])
    }
}

/// The trimmed stdout of a git command that worked. A missing git, a folder
/// with no repository and each other failure give `None`.
fn run_git(args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// Finds the commit SHA and the repository. A flag always wins. git runs
/// only when the flags and the env do not give the value.
pub fn detect(
    flag_sha: Option<&str>,
    flag_repository: Option<&str>,
    env: &dyn Fn(&str) -> Option<String>,
    git: &dyn Git,
) -> Detected {
    let mut warnings = Vec::new();
    let sha = match flag_sha {
        Some(sha) => Some(Found {
            value: sha.to_owned(),
            source: Source::Flag,
        }),
        None => sha_from_env(env, &mut warnings).or_else(|| sha_from_git(git, &mut warnings)),
    };
    let repository = match flag_repository {
        Some(repository) => Some(Found {
            value: repository.to_owned(),
            source: Source::Flag,
        }),
        None => repository_from_env(env, &mut warnings).or_else(|| repository_from_git(git, &mut warnings)),
    };
    Detected {
        sha,
        repository,
        warnings,
    }
}

/// The commit SHA of the CI env, else of git. `sourcemaps upload` uses it as
/// the default release.
pub fn commit(env: &dyn Fn(&str) -> Option<String>, git: &dyn Git) -> Option<Found> {
    let mut warnings = Vec::new();
    sha_from_env(env, &mut warnings).or_else(|| sha_from_git(git, &mut warnings))
}

fn non_empty(env: &dyn Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    env(name)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn sha_from_env(env: &dyn Fn(&str) -> Option<String>, warnings: &mut Vec<String>) -> Option<Found> {
    for &name in SHA_VARS {
        let Some(value) = non_empty(env, name) else {
            continue;
        };
        let value = value.to_ascii_lowercase();
        if is_sha(&value) {
            return Some(Found {
                value,
                source: Source::Env(name),
            });
        }
        warnings.push(format!(
            "{name} is not a commit SHA of 7 to 40 hex characters. The CLI does not use it."
        ));
    }
    None
}

fn sha_from_git(git: &dyn Git, warnings: &mut Vec<String>) -> Option<Found> {
    let value = git.head()?.to_ascii_lowercase();
    if is_sha(&value) {
        return Some(Found {
            value,
            source: Source::Git,
        });
    }
    warnings.push(format!(
        "The commit {value} of git is not a SHA of 7 to 40 hex characters. The CLI sends no commit. Pass --commit to send one."
    ));
    None
}

fn repository_from_env(env: &dyn Fn(&str) -> Option<String>, warnings: &mut Vec<String>) -> Option<Found> {
    let circle = match (
        non_empty(env, "CIRCLE_PROJECT_USERNAME"),
        non_empty(env, "CIRCLE_PROJECT_REPONAME"),
    ) {
        (Some(owner), Some(name)) => Some((CIRCLE_REPOSITORY, format!("{owner}/{name}"))),
        _ => None,
    };
    let candidates = REPOSITORY_VARS
        .iter()
        .filter_map(|&name| non_empty(env, name).map(|value| (name, value)))
        .chain(circle);
    for (name, value) in candidates {
        if is_repository(&value) {
            return Some(Found {
                value,
                source: Source::Env(name),
            });
        }
        warnings.push(format!(
            "{name} gives {value}, which is not owner/name. The CLI does not use it."
        ));
    }
    None
}

fn repository_from_git(git: &dyn Git, warnings: &mut Vec<String>) -> Option<Found> {
    let path = remote_path(&git.origin()?)?;
    if is_repository(&path) {
        return Some(Found {
            value: path,
            source: Source::Git,
        });
    }
    warnings.push(format!(
        "The origin remote of git gives {path}, which is not owner/name. The CLI sends no repository. Pass --repository owner/name to send one."
    ));
    None
}

/// The path of a remote URL with no `.git` at the end, for example
/// `acme/shop`. The URL can be `https://host/acme/shop.git`,
/// `ssh://git@host:2222/acme/shop.git` or `git@host:acme/shop.git`. A local
/// path or a `file://` URL gives `None`. The answer never holds the user
/// name or the password of the URL.
pub fn remote_path(url: &str) -> Option<String> {
    let url = url.trim();
    let path = if let Some((scheme, rest)) = url.split_once("://") {
        if scheme.eq_ignore_ascii_case("file") {
            return None;
        }
        let (host, path) = rest.split_once('/')?;
        if host.is_empty() {
            return None;
        }
        path
    } else {
        // The scp form: [user@]host:path. A colon after a slash, or a
        // one-letter drive of Windows, is a local path.
        let (host, path) = url.split_once(':')?;
        if host.is_empty() || host.contains(['/', '\\']) || host.len() == 1 {
            return None;
        }
        path
    };
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path).trim_end_matches('/');
    (!path.is_empty()).then(|| path.to_owned())
}

/// 7 to 40 lowercase hex characters, the rule of the server.
pub fn is_sha(text: &str) -> bool {
    (7..=40).contains(&text.len()) && text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// `owner/name` with at most 200 characters, the rule of the server.
pub fn is_repository(text: &str) -> bool {
    let part = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
    };
    text.len() <= 200
        && text
            .split_once('/')
            .is_some_and(|(owner, name)| part(owner) && part(name))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::HashMap;

    use super::*;

    const SHA: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";

    /// The env pairs of one CI, and the sources that they give.
    type Case = (&'static [(&'static str, &'static str)], Source, Source);

    /// A git with fixed answers that counts its calls.
    #[derive(Default)]
    struct FakeGit {
        head: Option<&'static str>,
        origin: Option<&'static str>,
        calls: Cell<u32>,
    }

    impl Git for FakeGit {
        fn head(&self) -> Option<String> {
            self.calls.set(self.calls.get() + 1);
            self.head.map(str::to_owned)
        }

        fn origin(&self) -> Option<String> {
            self.calls.set(self.calls.get() + 1);
            self.origin.map(str::to_owned)
        }
    }

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        move |name| map.get(name).cloned()
    }

    fn found(value: &str, source: Source) -> Found {
        Found {
            value: value.to_owned(),
            source,
        }
    }

    #[test]
    fn the_remote_path_comes_from_each_url_form() {
        for (url, path) in [
            ("https://github.com/acme/shop.git", "acme/shop"),
            ("https://github.com/acme/shop", "acme/shop"),
            ("https://github.com/acme/shop/", "acme/shop"),
            ("https://user:secret@github.com/acme/shop.git", "acme/shop"),
            ("http://git.example.com:8080/acme/shop.git", "acme/shop"),
            ("git@github.com:acme/shop.git", "acme/shop"),
            ("git@gitlab.example.com:acme/shop", "acme/shop"),
            ("ssh://git@github.com/acme/shop.git", "acme/shop"),
            ("ssh://git@git.example.com:2222/acme/shop.git", "acme/shop"),
            ("git://git.example.com/acme/shop.git", "acme/shop"),
            ("https://gitlab.example.com/acme/web/shop.git", "acme/web/shop"),
        ] {
            assert_eq!(remote_path(url).as_deref(), Some(path), "{url}");
        }
    }

    #[test]
    fn a_local_remote_has_no_path() {
        for url in [
            "/srv/git/shop.git",
            "../shop",
            "file:///srv/git/shop.git",
            "C:\\git\\shop",
            "https:///acme/shop",
            "",
        ] {
            assert_eq!(remote_path(url), None, "{url}");
        }
    }

    #[test]
    fn the_path_never_holds_the_credentials() {
        let path = remote_path("https://ci:hunter2@github.com/acme/shop.git").expect("a path");

        assert!(!path.contains("hunter2"), "{path}");
    }

    #[test]
    fn the_rules_match_the_server() {
        assert!(is_sha(SHA));
        assert!(is_sha("a1b2c3d"));
        assert!(!is_sha("a1b2c3"));
        assert!(!is_sha("HEAD"));
        assert!(!is_sha(&"a".repeat(64)));
        assert!(is_repository("acme/shop"));
        assert!(is_repository("my.org/my_repo-2"));
        assert!(!is_repository("acme"));
        assert!(!is_repository("acme/web/shop"));
        assert!(!is_repository("https://github.com/acme/shop"));
    }

    #[test]
    fn the_flags_win_and_git_does_not_run() {
        let git = FakeGit {
            head: Some(SHA),
            origin: Some("https://github.com/acme/shop.git"),
            ..FakeGit::default()
        };
        let env = env_of(&[("GITHUB_SHA", "ffffffff"), ("GITHUB_REPOSITORY", "acme/env")]);

        let detected = detect(Some("ABC1234"), Some("acme/flag"), &env, &git);

        assert_eq!(detected.sha, Some(found("ABC1234", Source::Flag)));
        assert_eq!(detected.repository, Some(found("acme/flag", Source::Flag)));
        assert_eq!(git.calls.get(), 0);
    }

    #[test]
    fn the_env_wins_over_git() {
        let git = FakeGit {
            head: Some("1111111111111111111111111111111111111111"),
            origin: Some("git@github.com:acme/git.git"),
            ..FakeGit::default()
        };
        let upper = SHA.to_uppercase();
        let env = env_of(&[("GITHUB_SHA", &upper), ("GITHUB_REPOSITORY", "acme/env")]);

        let detected = detect(None, None, &env, &git);

        assert_eq!(detected.sha, Some(found(SHA, Source::Env("GITHUB_SHA"))));
        assert_eq!(
            detected.repository,
            Some(found("acme/env", Source::Env("GITHUB_REPOSITORY")))
        );
        assert_eq!(git.calls.get(), 0);
    }

    #[test]
    fn each_ci_gives_its_variables() {
        let git = FakeGit::default();
        let cases: [Case; 3] = [
            (
                &[("CI_COMMIT_SHA", SHA), ("CI_PROJECT_PATH", "acme/shop")],
                Source::Env("CI_COMMIT_SHA"),
                Source::Env("CI_PROJECT_PATH"),
            ),
            (
                &[("BITBUCKET_COMMIT", SHA), ("BITBUCKET_REPO_FULL_NAME", "acme/shop")],
                Source::Env("BITBUCKET_COMMIT"),
                Source::Env("BITBUCKET_REPO_FULL_NAME"),
            ),
            (
                &[
                    ("CIRCLE_SHA1", SHA),
                    ("CIRCLE_PROJECT_USERNAME", "acme"),
                    ("CIRCLE_PROJECT_REPONAME", "shop"),
                ],
                Source::Env("CIRCLE_SHA1"),
                Source::Env(CIRCLE_REPOSITORY),
            ),
        ];

        for (pairs, sha_source, repository_source) in cases {
            let detected = detect(None, None, &env_of(pairs), &git);

            assert_eq!(detected.sha, Some(found(SHA, sha_source)), "{pairs:?}");
            assert_eq!(
                detected.repository,
                Some(found("acme/shop", repository_source)),
                "{pairs:?}"
            );
        }
    }

    #[test]
    fn git_fills_what_the_env_does_not_give() {
        let git = FakeGit {
            head: Some(SHA),
            origin: Some("https://github.com/acme/shop.git"),
            ..FakeGit::default()
        };

        let detected = detect(None, None, &env_of(&[]), &git);

        assert_eq!(detected.sha, Some(found(SHA, Source::Git)));
        assert_eq!(detected.repository, Some(found("acme/shop", Source::Git)));
        assert!(detected.warnings.is_empty(), "{:?}", detected.warnings);
    }

    #[test]
    fn a_bad_value_gives_a_warning_and_the_next_source() {
        let git = FakeGit {
            head: Some(SHA),
            origin: Some("https://gitlab.example.com/acme/web/shop.git"),
            ..FakeGit::default()
        };
        let env = env_of(&[("GITHUB_SHA", "not-a-sha"), ("CI_PROJECT_PATH", "acme/web/shop")]);

        let detected = detect(None, None, &env, &git);

        assert_eq!(detected.sha, Some(found(SHA, Source::Git)));
        assert_eq!(detected.repository, None);
        assert_eq!(detected.warnings.len(), 3, "{:?}", detected.warnings);
    }

    #[test]
    fn no_git_gives_nothing() {
        let detected = detect(None, None, &env_of(&[]), &FakeGit::default());

        assert_eq!(detected, Detected::default());
    }
}
