//! `mothtrap auth status`: show the active URL, the token and the project,
//! the source of each setting, and the answer of `GET /api/v1/me`.
//!
//! The CLI never shows the token. It shows only a masked hint, for example
//! `7|••••0001`. If the server check fails, `data` still holds the local
//! settings, so the user sees which token the server rejected.

use clap::Args;
use serde_json::{Value, json};

use crate::commands::me::{self, MIN_SERVER_VERSION};
use crate::commands::{Context, Reply};
use crate::config::{Setting, Settings};
use crate::error::{Error, Kind};
use crate::output;
use crate::registry::Meta;

/// The registry entry of `mothtrap auth status`.
pub const META: Meta = Meta {
    path: &["auth", "status"],
    examples: &[
        "mothtrap auth status",
        "mothtrap auth status --fields url,source,token",
        "MOTHTRAP_URL=https://errors.example.com mothtrap auth status --json",
    ],
    endpoint: Some("GET /api/v1/me (server v0.7.0), with any product ability."),
    ability: None,
    data: "{url, project, source{url, token, project}, user{id, name, email}, organizations[{id, name, slug, role}], token{hint, id, name, abilities, expires_at, last_used_at}, server{version, protocol}}",
    exit_codes: &[
        Kind::Unexpected,
        Kind::Usage,
        Kind::NoCredentials,
        Kind::TokenRejected,
        Kind::MissingAbility,
        Kind::Server,
        Kind::Network,
        Kind::RateLimited,
        Kind::ServerTooOld,
        Kind::LocalFile,
    ],
    writes: false,
    needs_person: false,
};

/// The arguments of `mothtrap auth status`. The command has no flags of its own.
#[derive(Debug, Clone, Default, Args)]
pub struct StatusArgs {}

/// Runs the command. The data is `{url, project, source, user, organizations, token, server}`.
pub async fn run(_args: &StatusArgs, context: &Context) -> Result<Reply, Error> {
    let settings = context.settings()?;
    let mut data = local_data(&settings);
    let result = async {
        let client = context.client_with(&settings)?;
        let fix = format!("Update the server to {MIN_SERVER_VERSION} or later.");
        me::fetch(&client, "auth status", &fix).await
    }
    .await;
    match result {
        Ok(me) => {
            if let Some(token) = data["token"].as_object_mut()
                && let Some(fields) = me.data["token"].as_object()
            {
                for (key, value) in fields {
                    token.insert(key.clone(), value.clone());
                }
            }
            data["user"] = me.data["user"].clone();
            data["organizations"] = me.data.get("organizations").cloned().unwrap_or_else(|| json!([]));
            data["server"] = me.data["server"].clone();
            let text = text(&data);
            Ok(Reply::Text { data, text })
        }
        Err(error) => {
            let error = match (error.kind(), settings.url.as_ref()) {
                (Kind::TokenRejected, Some(url)) => super::token_rejected(
                    &me::token_page(&url.value),
                    settings.token.as_ref().map(|token| &token.source),
                ),
                _ => error,
            };
            let text = text(&data);
            Ok(Reply::Partial {
                data,
                text,
                errors: vec![error],
            })
        }
    }
}

/// The settings with no server call: the values, their sources and the hint
/// of the token.
fn local_data(settings: &Settings) -> Value {
    fn source<T>(setting: Option<&Setting<T>>) -> Value {
        setting.map_or(Value::Null, |setting| setting.source.to_json())
    }
    json!({
        "url": settings.url.as_ref().map(|url| url.value.clone()),
        "project": settings.project.as_ref().map(|project| project.value.clone()),
        "source": {
            "url": source(settings.url.as_ref()),
            "token": source(settings.token.as_ref()),
            "project": source(settings.project.as_ref()),
        },
        "user": null,
        "organizations": [],
        "token": settings.token.as_ref().map(|token| json!({"hint": token.value.hint()})),
        "server": null,
    })
}

fn text(data: &Value) -> String {
    let line = |label: &str, value: &Value, source: &Value| match value {
        Value::Null => format!("{label}: none"),
        value => match source["kind"].as_str() {
            Some(kind) => {
                let from = source["from"]
                    .as_str()
                    .map(|from| format!(" {from}"))
                    .unwrap_or_default();
                format!("{label}: {} (from {kind}{from})", output::cell(value))
            }
            None => format!("{label}: {}", output::cell(value)),
        },
    };
    let mut lines = vec![
        line("URL", &data["url"], &data["source"]["url"]),
        line("Token", &data["token"]["hint"], &data["source"]["token"]),
        line("Project", &data["project"], &data["source"]["project"]),
    ];
    if data["user"].is_object() {
        lines.extend(super::identity_lines(data));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::config::{Secret, Source};

    #[test]
    fn the_local_data_masks_the_token_and_names_each_source() {
        let settings = Settings {
            login_url: None,
            url: Some(Setting {
                value: "https://x.example".to_owned(),
                source: Source::Flag,
            }),
            token: Some(Setting {
                value: Secret::new("7|abcdefghijklmnopqrstuvwxyz"),
                source: Source::UserFile(PathBuf::from("/home/ana/.config/mothtrap/config.toml")),
            }),
            project: None,
            warnings: Vec::new(),
        };

        let data = local_data(&settings);

        assert_eq!(data["token"], json!({"hint": "7|••••wxyz"}));
        assert_eq!(data["source"]["url"], json!({"kind": "flag", "from": null}));
        assert_eq!(
            data["source"]["token"],
            json!({"kind": "user_file", "from": "/home/ana/.config/mothtrap/config.toml"})
        );
        assert_eq!(data["source"]["project"], Value::Null);
        let text = text(&data);
        assert!(!text.contains("abcdefghij"), "{text}");
        assert!(
            text.contains("Token: 7|••••wxyz (from user_file /home/ana/.config/mothtrap/config.toml)"),
            "{text}"
        );
        assert!(text.contains("Project: none"), "{text}");
    }
}
