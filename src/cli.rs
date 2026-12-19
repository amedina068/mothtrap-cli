//! The clap tree of the CLI.

use clap::{ArgAction, Parser};

// The binary handles the version flag. Clap does not print it, because all
// stdout goes through the output module.

/// The client CLI of Mothtrap, the self-hosted error tracker.
#[derive(Debug, Parser)]
#[command(name = "mothtrap", disable_version_flag = true, arg_required_else_help = true)]
pub struct Cli {
    /// Print the version.
    #[arg(short = 'V', long, action = ArgAction::SetTrue)]
    pub version: bool,
}
