//! `mothtrap issues comment <ID> --body <TEXT|->`: add a comment to an
//! issue as the user of the token.
//!
//! Each call adds a new comment, so a second run adds a second comment.
//! `--body -` reads the text from stdin. The CLI removes the line breaks at
//! the end of the text.

use std::io::{self, IsTerminal, Read};

use clap::Args;
use reqwest::Method;
use serde_json::json;

use super::change;
use super::{WRITE_ABILITY, issue_not_found, one_line, parse_one, resolve_one};
use crate::commands::{Context, Reply};
use crate::error::{Error, Kind};
use crate::output;
use crate::registry::Meta;

/// The registry entry of `mothtrap issues comment`.
pub const META: Meta = Meta {
    path: &["issues", "comment"],
    examples: &[
        "mothtrap issues comment MOTH-123 --body \"Fixed in abc123: the card can be null.\"",
        "mothtrap issues comment 41 --body - < notes.txt",
        "git log -1 --format=%B | mothtrap issues comment MOTH-123 --body -",
    ],
    endpoint: Some("POST /api/v1/issues/{issue}/comments with {body}. Not idempotent: each call adds a comment."),
    ability: Some(WRITE_ABILITY),
    data: "{comment{id, body, user{id, name}, created_at}}",
    exit_codes: change::EXIT_CODES,
    writes: true,
    needs_person: false,
};

/// The arguments of `mothtrap issues comment`.
#[derive(Debug, Clone, Args)]
pub struct CommentArgs {
    /// The id or the short id of the issue, for example 123 or MOTH-123.
    #[arg(value_name = "ID|SHORT-ID")]
    pub id: String,

    /// The plain text of the comment, 1 to 10,000 characters. Give - to read the text from stdin.
    #[arg(long, value_name = "TEXT|-", required = true, allow_hyphen_values = true)]
    pub body: String,
}

/// Runs the command. The data is `{comment}`.
pub async fn run(args: &CommentArgs, context: &Context) -> Result<Reply, Error> {
    let issue = parse_one(&args.id)?;
    let body = if args.body == "-" {
        read_stdin(context)?
    } else {
        args.body.clone()
    };
    if body.trim().is_empty() {
        return Err(Error::usage(
            "empty_comment",
            "The comment has no text.",
            "Give the text with --body \"...\", or send it on stdin with --body -.",
        ));
    }
    let client = context.client()?;
    let issue = resolve_one(&client, issue).await?;
    let answer = client
        .send(Method::POST, &issue.path("/comments"), Some(&json!({ "body": body })))
        .await
        .map_err(|error| match error.kind() {
            Kind::NotFound => issue_not_found(&issue.input),
            _ => error,
        })?
        .json();
    let Some(comment) = answer.get("data").filter(|data| data.is_object()) else {
        return Err(Error::new(
            Kind::Unexpected,
            format!(
                "The answer of POST {} has no comment in \"data\".",
                issue.path("/comments")
            ),
            "Check that --url is a Mothtrap instance. Then report this problem to the administrator.",
        ));
    };
    let text = format!(
        "Added comment {} to {}.",
        output::cell(&comment["id"]),
        one_line(&issue.input)
    );
    Ok(Reply::Text {
        data: json!({ "comment": comment }),
        text,
    })
}

/// The text on stdin, with no line break at the end. If stdin is a
/// terminal, a person types the text. That is a prompt, so `--no-input`,
/// `CI=true` and `MOTHTRAP_NO_INPUT=1` stop it.
fn read_stdin(context: &Context) -> Result<String, Error> {
    let stdin = io::stdin();
    if stdin.is_terminal() {
        if !context.output.can_prompt() {
            return Err(Error::usage(
                "stdin_is_a_terminal",
                "--body - reads the comment from stdin, but stdin is a terminal and prompts are off.",
                "Send the text on stdin, for example: echo \"Fixed.\" | mothtrap issues comment <ID> --body -",
            ));
        }
        context
            .output
            .messages()
            .info("Type the comment. Then press Ctrl-D on an empty line.");
    }
    let mut text = String::new();
    stdin.lock().read_to_string(&mut text).map_err(|error| {
        Error::file(
            "file_error",
            format!("Cannot read the comment from stdin ({error})."),
            "Send UTF-8 text on stdin.",
        )
    })?;
    Ok(without_end_breaks(&text).to_owned())
}

fn without_end_breaks(text: &str) -> &str {
    text.trim_end_matches(['\n', '\r'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_line_breaks_at_the_end_go() {
        assert_eq!(without_end_breaks("Fixed.\n"), "Fixed.");
        assert_eq!(without_end_breaks("a\r\n\r\n"), "a");
        assert_eq!(without_end_breaks("  a\nb  \n"), "  a\nb  ");
    }
}
