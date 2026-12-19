//! The commands. Each command has its own module and returns its `data`, or
//! an [`Error`]. `crate::run` writes the result.

pub mod api;

use crate::client::Client;
use crate::config::{self, Flags, Lookup, Settings};
use crate::error::Error;
use crate::output::Output;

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
        let settings = self.settings()?;
        let url = settings.require_url()?;
        let token = settings.require_token()?;
        Client::new(url, token.clone(), self.output.messages())
    }
}
