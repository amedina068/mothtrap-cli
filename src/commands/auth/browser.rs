//! The browser opener of the device login.
//!
//! The CLI opens the approval page only when a person can see a browser on
//! this computer. It never uses a shell: the URL is one argument of the
//! opener program.
//!
//! - `MOTHTRAP_BROWSER` names the opener program, if it is set.
//! - Else Linux and the BSDs use `xdg-open`, macOS uses `open`, and Windows
//!   uses `rundll32 url.dll,FileProtocolHandler`. `start` is a built-in
//!   command of `cmd.exe`, so it needs a shell.

use std::process::{Command, Stdio};

use reqwest::Url;

/// The env variable that names the opener program.
pub const BROWSER_ENV: &str = "MOTHTRAP_BROWSER";

/// Why the CLI does not open a browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    /// `--no-browser`.
    Flag,
    /// `CI` is set to true.
    Ci,
    /// The CLI runs over SSH.
    Ssh,
    /// No `DISPLAY` and no `WAYLAND_DISPLAY` on Linux or a BSD.
    NoDisplay,
}

impl Skip {
    /// The reason as a sentence.
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Flag => "--no-browser is set",
            Self::Ci => "the CLI runs in CI",
            Self::Ssh => "the CLI runs over SSH",
            Self::NoDisplay => "this computer has no display",
        }
    }
}

/// The skip rule that applies, or `None` when the CLI can open a browser.
/// `env` reads one env variable. `needs_display` is true on Linux and the BSDs.
pub fn skip_rule(no_browser: bool, needs_display: bool, env: impl Fn(&str) -> Option<String>) -> Option<Skip> {
    let set = |key: &str| env(key).is_some_and(|value| !value.trim().is_empty());
    let ci = env("CI").is_some_and(|value| value.eq_ignore_ascii_case("true") || value == "1");
    if no_browser {
        Some(Skip::Flag)
    } else if ci {
        Some(Skip::Ci)
    } else if set("SSH_CONNECTION") || set("SSH_CLIENT") || set("SSH_TTY") {
        Some(Skip::Ssh)
    } else if needs_display && !set("DISPLAY") && !set("WAYLAND_DISPLAY") {
        Some(Skip::NoDisplay)
    } else {
        None
    }
}

/// True when this operating system needs `DISPLAY` or `WAYLAND_DISPLAY` for a
/// browser.
pub const fn needs_display() -> bool {
    !cfg!(any(target_os = "macos", windows))
}

/// The opener command for `url`, with no shell. `program` is the value of
/// `MOTHTRAP_BROWSER`, if it is set.
pub fn opener(program: Option<&str>, url: &Url) -> Command {
    let mut command = match program.map(str::trim).filter(|program| !program.is_empty()) {
        Some(program) => Command::new(program),
        None if cfg!(target_os = "macos") => Command::new("open"),
        None if cfg!(windows) => {
            let mut command = Command::new("rundll32");
            command.arg("url.dll,FileProtocolHandler");
            command
        }
        None => Command::new("xdg-open"),
    };
    command.arg(url.as_str());
    command
}

/// Starts the opener for `url` and does not wait for it, because some
/// openers wait until the browser closes. A thread collects the exit status.
/// The error text names the program that did not start.
pub fn open(url: &Url) -> Result<(), String> {
    let program = std::env::var(BROWSER_ENV).ok();
    let mut command = opener(program.as_deref(), url);
    let name = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("{name}: {error}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |key| {
            pairs
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    #[test]
    fn a_display_and_no_skip_rule_opens_the_browser() {
        assert_eq!(skip_rule(false, true, env_of(&[("DISPLAY", ":0")])), None);
        assert_eq!(
            skip_rule(false, true, env_of(&[("WAYLAND_DISPLAY", "wayland-1")])),
            None
        );
        assert_eq!(
            skip_rule(false, false, env_of(&[])),
            None,
            "macOS and Windows need no display"
        );
        assert_eq!(
            skip_rule(false, true, env_of(&[("DISPLAY", ":0"), ("CI", "false")])),
            None
        );
    }

    #[test]
    fn each_skip_rule_has_its_reason() {
        assert_eq!(skip_rule(true, true, env_of(&[("DISPLAY", ":0")])), Some(Skip::Flag));
        assert_eq!(
            skip_rule(false, true, env_of(&[("DISPLAY", ":0"), ("CI", "true")])),
            Some(Skip::Ci)
        );
        assert_eq!(skip_rule(false, false, env_of(&[("CI", "1")])), Some(Skip::Ci));
        for key in ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"] {
            let env = move |name: &str| match name {
                "DISPLAY" => Some(":0".to_owned()),
                name if name == key => Some("x".to_owned()),
                _ => None,
            };
            assert_eq!(skip_rule(false, true, env), Some(Skip::Ssh), "{key}");
        }
        assert_eq!(skip_rule(false, true, env_of(&[])), Some(Skip::NoDisplay));
        assert_eq!(
            skip_rule(false, true, env_of(&[("DISPLAY", " ")])),
            Some(Skip::NoDisplay)
        );
        assert_eq!(Skip::NoDisplay.reason(), "this computer has no display");
    }

    #[test]
    fn the_opener_gets_the_url_as_one_argument() {
        let url = Url::parse("https://x.example/device?code=BCDF-GHJK&a=b").expect("a URL");

        let command = opener(Some("/usr/local/bin/my-browser"), &url);

        assert_eq!(command.get_program(), "/usr/local/bin/my-browser");
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, [url.as_str()]);
    }

    #[test]
    fn the_default_opener_depends_on_the_operating_system() {
        let url = Url::parse("https://x.example/device").expect("a URL");

        let command = opener(None, &url);

        let expected = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(windows) {
            "rundll32"
        } else {
            "xdg-open"
        };
        assert_eq!(command.get_program(), expected);
        assert_eq!(command.get_args().last(), Some(std::ffi::OsStr::new(url.as_str())));
    }
}
