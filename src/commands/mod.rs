//! The commands. Each command has its own module and returns its `data`, or
//! an [`Error`]. `crate::execute` writes the result.
//!
//! Each module also has a `META` entry for `crate::registry::REGISTRY`.

pub mod api;
pub mod auth;
pub mod completion;
pub mod deploys;
pub mod describe;
pub mod doctor;
pub mod events;
pub mod issues;
pub mod mcp;
pub mod me;
pub mod projects;
pub mod releases;
pub mod skills;
pub mod sourcemaps;

use clap::Args;
use serde_json::Value;

use crate::client::{Client, Pages, with_query};
use crate::config::{self, Flags, Lookup, Settings};
use crate::error::Error;
use crate::output::Output;

/// The result of a command that worked.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// The `data` of the envelope. Text mode prints it as pretty JSON.
    Data(Value),
    /// The `data` of the envelope, and the text that text mode prints.
    Text { data: Value, text: String },
    /// Text that goes to stdout as it is in each mode, for example a
    /// completion script.
    Raw(String),
    /// A batch with one or more failed items. `data` keeps the items that
    /// worked, and `errors` has the failures. The exit code is the code of
    /// the first error.
    Partial {
        data: Value,
        text: String,
        errors: Vec<Error>,
    },
}

impl Reply {
    /// The exit code of the reply: 0, or the code of the first error of a
    /// partial failure.
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Partial { errors, .. } => errors.first().map_or(0, Error::exit_code),
            _ => 0,
        }
    }
}

/// What each command gets: the global flags and the output.
#[derive(Debug)]
pub struct Context {
    pub flags: Flags,
    pub output: Output,
}

impl Context {
    /// Resolves the settings from the flags, the env and the files. The
    /// warnings go to stderr.
    pub fn settings(&self) -> Result<Settings, Error> {
        let env = |name: &str| std::env::var(name).ok();
        let settings = config::resolve(&Lookup {
            flags: self.flags.clone(),
            env: &env,
            cwd: std::env::current_dir().ok(),
            user_file: config::user_config_path(),
        })?;
        for warning in &settings.warnings {
            self.output.messages().warn(warning);
        }
        Ok(settings)
    }

    /// A client for the resolved URL and token. Without them, the error has
    /// exit code 10.
    pub fn client(&self) -> Result<Client, Error> {
        self.client_with(&self.settings()?)
    }

    /// A client for settings that the command already resolved. Without a
    /// URL or a token, the error has exit code 10.
    pub fn client_with(&self, settings: &Settings) -> Result<Client, Error> {
        let url = settings.require_url()?;
        let token = settings.require_token()?;
        Client::new(url, token.clone(), self.output.messages())
    }
}

/// The page flags of a list command: `--all`, `--limit` and `--cursor`.
#[derive(Debug, Clone, Default, Args)]
#[expect(
    clippy::doc_markdown,
    reason = "The doc comments are the help text, and the terminal shows backticks as they are."
)]
pub struct PageArgs {
    /// Get all the pages. Then next_cursor is null.
    #[arg(long, conflicts_with = "cursor")]
    pub all: bool,

    /// The number of records in each page of the server, from 1 to 100. The server default is 25.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u8).range(1..=100))]
    pub limit: Option<u8>,

    /// Start at this cursor: the next_cursor of an earlier page.
    #[arg(long, value_name = "CURSOR")]
    pub cursor: Option<String>,
}

impl PageArgs {
    /// The items of the first page, or of all the pages with `--all`, and
    /// the cursor of the next page. `path` is a list route with no
    /// `per_page`. `not_found` replaces the error of a `404`.
    pub async fn read(
        &self,
        client: &Client,
        path: &str,
        not_found: impl Fn() -> Error,
    ) -> Result<(Vec<Value>, Option<String>), Error> {
        let path = match self.limit {
            Some(limit) => with_query(path, &[("per_page", &limit.to_string())]),
            None => path.to_owned(),
        };
        let pages = client.pages(&path)?.starting_at(self.cursor.as_deref());
        read_pages(pages, self.all, not_found).await
    }
}

/// The items of the first page, or of all the pages with `all`, and the
/// cursor of the next page. `not_found` replaces the error of a `404`.
pub async fn read_pages(
    mut pages: Pages<'_>,
    all: bool,
    not_found: impl Fn() -> Error,
) -> Result<(Vec<Value>, Option<String>), Error> {
    let mut items = Vec::new();
    let mut next_cursor = None;
    loop {
        let page = pages.next().await.map_err(|error| match error.kind() {
            crate::error::Kind::NotFound => not_found(),
            _ => error,
        })?;
        let Some(page) = page else { break };
        items.extend(page.items);
        next_cursor = page.next_cursor;
        if !all {
            break;
        }
    }
    Ok((items, next_cursor))
}

/// A text table of `items` with the default `columns` (the field and the
/// header), or with the names of `--fields`. Each cell is on one line,
/// because the server values can come from the monitored app.
pub fn list_table(items: &[Value], columns: &[(&str, &str)], fields: &[String]) -> String {
    let columns: Vec<(String, String)> = if fields.is_empty() {
        columns
            .iter()
            .map(|(field, header)| ((*field).to_owned(), (*header).to_owned()))
            .collect()
    } else {
        fields
            .iter()
            .map(|field| (field.clone(), field.to_uppercase()))
            .collect()
    };
    let headers: Vec<String> = columns.iter().map(|(_, header)| header.clone()).collect();
    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|item| {
            columns
                .iter()
                .map(|(field, _)| issues::one_line(&crate::output::cell(&item[field])))
                .collect()
        })
        .collect();
    crate::output::table(&headers, &rows)
}

/// The hint after a list with more pages.
pub fn next_page_hint(text: &mut String, what: &str, next_cursor: Option<&str>) {
    if let Some(cursor) = next_cursor {
        text.push_str("\n\nMore ");
        text.push_str(what);
        text.push_str(" exist. Add --cursor ");
        text.push_str(cursor);
        text.push_str(" to the same command, or add --all.");
    }
}
