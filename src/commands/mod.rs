//! The commands. Each command has its own module and returns its `data`, or
//! an [`Error`]. `crate::execute` writes the result.
//!
//! Each module also has a `META` entry for `crate::registry::REGISTRY`.

pub mod api;
pub mod completion;
pub mod describe;
pub mod issues;
pub mod projects;

use serde_json::Value;

use crate::client::Client;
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
