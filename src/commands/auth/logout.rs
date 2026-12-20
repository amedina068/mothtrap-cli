//! `mothtrap auth logout`: remove the stored token of the active URL from
//! the user config file. The URL stays in the file, so a later `auth login`
//! needs no `--url`.
//!
//! The command is idempotent. With no stored token for the URL, it changes
//! nothing and exits 0 with `removed: false`.

use std::path::Path;

use clap::Args;
use serde_json::{Value, json};

use crate::commands::{Context, Reply};
use crate::config::{self, UserConfig};
use crate::error::{Error, Kind};
use crate::registry::Meta;

/// The registry entry of `mothtrap auth logout`.
pub const META: Meta = Meta {
    path: &["auth", "logout"],
    examples: &[
        "mothtrap auth logout",
        "mothtrap auth logout --url https://errors.example.com",
    ],
    endpoint: None,
    ability: None,
    data: "{url, removed}",
    exit_codes: &[Kind::Usage, Kind::LocalFile],
    writes: true,
    needs_person: false,
};

/// The arguments of `mothtrap auth logout`. The command has no flags of its own.
#[derive(Debug, Clone, Default, Args)]
pub struct LogoutArgs {}

/// Runs the command. The data is `{url, removed}`.
pub fn run(_args: &LogoutArgs, context: &Context) -> Result<Reply, Error> {
    let settings = context.settings()?;
    let url = settings.url.as_ref().map(|url| url.value.clone());
    let path = config::user_config_path();
    let mut removed = false;
    if let (Some(url), Some(path)) = (url.as_deref(), path.as_deref())
        && let Some(mut stored) = UserConfig::load(path)?
        && stored.token.is_some()
        && stored.url.as_deref() == Some(url)
    {
        stored.token = None;
        stored.save(path)?;
        removed = true;
    }
    if std::env::var("MOTHTRAP_TOKEN").is_ok_and(|value| !value.trim().is_empty()) {
        context
            .output
            .messages()
            .warn("MOTHTRAP_TOKEN is set. The CLI uses it until you remove it from the env.");
    }
    let data = json!({ "url": url, "removed": removed });
    let text = text(&data, path.as_deref());
    Ok(Reply::Text { data, text })
}

fn text(data: &Value, path: Option<&Path>) -> String {
    match (data["removed"].as_bool(), data["url"].as_str(), path) {
        (Some(true), Some(url), Some(path)) => {
            format!("Removed the stored token of {url} from {}.", path.display())
        }
        (_, Some(url), _) => format!("No stored token for {url}. Nothing changed."),
        _ => "No stored token. Nothing changed.".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_tells_what_changed() {
        let path = Path::new("/home/ana/.config/mothtrap/config.toml");

        assert_eq!(
            text(&json!({"url": "https://x.example", "removed": true}), Some(path)),
            "Removed the stored token of https://x.example from /home/ana/.config/mothtrap/config.toml."
        );
        assert_eq!(
            text(&json!({"url": "https://x.example", "removed": false}), Some(path)),
            "No stored token for https://x.example. Nothing changed."
        );
        assert_eq!(
            text(&json!({"url": null, "removed": false}), None),
            "No stored token. Nothing changed."
        );
    }
}
