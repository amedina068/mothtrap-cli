//! `mothtrap issues resolve <ID>...`: resolve issues now, in a release, or
//! in the next release.

use clap::Args;
use serde_json::{Value, json};

use super::change::{self, Change};
use super::{WRITE_ABILITY, one_line, parse_ids};
use crate::commands::{Context, Reply};
use crate::error::Error;
use crate::output;
use crate::registry::Meta;

/// The registry entry of `mothtrap issues resolve`.
pub const META: Meta = Meta {
    path: &["issues", "resolve"],
    examples: &[
        "mothtrap issues resolve MOTH-123",
        "mothtrap issues resolve MOTH-123 MOTH-124 --in-release shop@2.4.1",
        "mothtrap issues resolve 41 --next-release",
    ],
    endpoint: Some(
        "PATCH /api/v1/issues/{issue} with {status: resolved}, one request for each id. A server older than v0.8.0 gets the number of a short id.",
    ),
    ability: Some(WRITE_ABILITY),
    data: "{items[{id, short_id, ok, status, resolved_in_release, resolved_in_next_release} | {id, ok, error}]}",
    exit_codes: change::EXIT_CODES,
    writes: true,
    needs_person: false,
};

/// The arguments of `mothtrap issues resolve`.
#[derive(Debug, Clone, Args)]
pub struct ResolveArgs {
    /// The id or the short id of each issue, for example 123 or MOTH-123.
    #[arg(value_name = "ID|SHORT-ID", required = true, num_args = 1..)]
    pub ids: Vec<String>,

    /// Resolve in this release version. A new event of an older release then does not open the issue again.
    #[arg(long, value_name = "VERSION", conflicts_with = "next_release")]
    pub in_release: Option<String>,

    /// Resolve in the next release: the server uses the latest release of the issue.
    #[arg(long)]
    pub next_release: bool,
}

/// The fields of each item that worked.
const FIELDS: &[&str] = &["status", "resolved_in_release", "resolved_in_next_release"];

/// Runs the command. The data is `{items}`.
pub async fn run(args: &ResolveArgs, context: &Context) -> Result<Reply, Error> {
    let ids = parse_ids(&args.ids)?;
    let client = context.client()?;
    let change = Change {
        body: body(args),
        fields: FIELDS,
        describe,
        field_flags: &[],
    };
    change::run(&client, ids, &change, context).await
}

/// The body of each `PATCH`.
fn body(args: &ResolveArgs) -> Value {
    match (&args.in_release, args.next_release) {
        (Some(release), _) => json!({"status": "resolved", "in_release": release.trim()}),
        (None, true) => json!({"status": "resolved", "in_next_release": true}),
        (None, false) => json!({"status": "resolved"}),
    }
}

fn describe(item: &Value) -> String {
    let status = one_line(&output::cell(&item["status"]));
    match (&item["resolved_in_release"], item["resolved_in_next_release"] == true) {
        (Value::String(release), true) => format!("{status} in the next release ({})", one_line(release)),
        (Value::String(release), false) => format!("{status} in {}", one_line(release)),
        _ => status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(in_release: Option<&str>, next_release: bool) -> ResolveArgs {
        ResolveArgs {
            ids: vec!["1".to_owned()],
            in_release: in_release.map(str::to_owned),
            next_release,
        }
    }

    #[test]
    fn the_body_has_the_release_fields_of_the_flags() {
        assert_eq!(body(&args(None, false)), json!({"status": "resolved"}));
        assert_eq!(
            body(&args(Some(" shop@2.4.1 "), false)),
            json!({"status": "resolved", "in_release": "shop@2.4.1"})
        );
        assert_eq!(
            body(&args(None, true)),
            json!({"status": "resolved", "in_next_release": true})
        );
    }

    #[test]
    fn the_text_names_the_release() {
        assert_eq!(describe(&json!({"status": "resolved"})), "resolved");
        assert_eq!(
            describe(&json!({"status": "resolved", "resolved_in_release": "a@1"})),
            "resolved in a@1"
        );
        assert_eq!(
            describe(&json!({"status": "resolved", "resolved_in_release": "a@1", "resolved_in_next_release": true})),
            "resolved in the next release (a@1)"
        );
    }
}
