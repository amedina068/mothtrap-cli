//! `mothtrap issues unresolve <ID>...`: set resolved or muted issues back
//! to unresolved.

use clap::Args;
use serde_json::{Value, json};

use super::change::{self, Change};
use super::{WRITE_ABILITY, one_line, parse_ids};
use crate::commands::{Context, Reply};
use crate::error::Error;
use crate::output;
use crate::registry::Meta;

/// The registry entry of `mothtrap issues unresolve`.
pub const META: Meta = Meta {
    path: &["issues", "unresolve"],
    examples: &[
        "mothtrap issues unresolve MOTH-123",
        "mothtrap issues unresolve 41 42 MOTH-43",
    ],
    endpoint: Some(
        "PATCH /api/v1/issues/{issue} with {status: unresolved}, one request for each id. A server older than v0.8.0 gets the number of a short id.",
    ),
    ability: Some(WRITE_ABILITY),
    data: "{items[{id, short_id, ok, status} | {id, ok, error}]}",
    exit_codes: change::EXIT_CODES,
    writes: true,
    needs_person: false,
};

/// The arguments of `mothtrap issues unresolve`.
#[derive(Debug, Clone, Args)]
pub struct UnresolveArgs {
    /// The id or the short id of each issue, for example 123 or MOTH-123.
    #[arg(value_name = "ID|SHORT-ID", required = true, num_args = 1..)]
    pub ids: Vec<String>,
}

/// Runs the command. The data is `{items}`.
pub async fn run(args: &UnresolveArgs, context: &Context) -> Result<Reply, Error> {
    let ids = parse_ids(&args.ids)?;
    let client = context.client()?;
    let change = Change {
        body: json!({"status": "unresolved"}),
        fields: &["status"],
        describe,
        field_flags: &[],
    };
    change::run(&client, ids, &change, context).await
}

fn describe(item: &Value) -> String {
    one_line(&output::cell(&item["status"]))
}
