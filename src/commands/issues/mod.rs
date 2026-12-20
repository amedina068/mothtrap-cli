//! `mothtrap issues`: list, show and change the issues of a project, and
//! read and write their comments.
//!
//! An issue argument is a number or a short id, for example `MOTH-123`.
//!
//! - Server v0.8.0 and later (slice S6) take the short id in
//!   `/issues/{issue}`. The CLI sends it as the user gave it, and the server
//!   checks the prefix. A wrong prefix gets 404.
//! - An older server takes only the number. The CLI strips the prefix and
//!   sends the number. The issue id is unique in the instance.

pub mod assign;
pub mod change;
pub mod comment;
pub mod comments;
pub mod list;
pub mod mute;
pub mod resolve;
pub mod show;
pub mod unresolve;

use crate::client::{Client, path_segment};
use crate::commands::me::{self, Feature};
use crate::error::{Error, Kind};

/// The ability of each read route of this group.
pub const ABILITY: &str = "issues:read";

/// The ability of each write route of this group.
pub const WRITE_ABILITY: &str = "issues:write";

/// One issue argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueRef {
    /// The text that the user gave, with no spaces at the ends.
    pub input: String,
    /// The number of the issue.
    pub id: u64,
    /// True when the path has the short id. Then the server checks the
    /// prefix.
    pub server_checks_prefix: bool,
}

impl IssueRef {
    /// The API path of the issue with `rest` after it, for example
    /// `/issues/MOTH-12/comments` for `/comments`.
    pub fn path(&self, rest: &str) -> String {
        if self.server_checks_prefix {
            format!("/issues/{}{rest}", path_segment(&self.input))
        } else {
            format!("/issues/{}{rest}", self.id)
        }
    }

    /// True when the user gave a short id, not a number.
    pub fn is_short_id(&self) -> bool {
        short_id_prefix(&self.input).is_some()
    }
}

/// The issue of one argument. A bad id is a usage error (exit 2).
pub fn parse_one(input: &str) -> Result<IssueRef, Error> {
    let id = parse_issue_id(input).ok_or_else(|| invalid_id(input))?;
    Ok(IssueRef {
        input: input.trim().to_owned(),
        id,
        server_checks_prefix: false,
    })
}

/// The issue of each argument. A bad id stops the command before the first
/// request.
pub fn parse_ids(inputs: &[String]) -> Result<Vec<IssueRef>, Error> {
    inputs.iter().map(|input| parse_one(input)).collect()
}

/// Puts each short id into the paths when the server takes short ids
/// (v0.8.0 and later). On an older server, the paths keep the number. A
/// list with numbers only needs no version check.
pub async fn use_short_ids(client: &Client, issues: &mut [IssueRef]) -> Result<(), Error> {
    if !issues.iter().any(IssueRef::is_short_id) || !me::server_supports(client, Feature::ShortIds).await? {
        return Ok(());
    }
    for issue in issues.iter_mut().filter(|issue| issue.is_short_id()) {
        issue.server_checks_prefix = true;
    }
    Ok(())
}

/// [`parse_one`] and [`use_short_ids`] for a command with one issue.
pub async fn resolve_one(client: &Client, issue: IssueRef) -> Result<IssueRef, Error> {
    let mut issues = [issue];
    use_short_ids(client, &mut issues).await?;
    let [issue] = issues;
    Ok(issue)
}

/// The error for text that is not an issue id (exit 2).
pub fn invalid_id(input: &str) -> Error {
    Error::usage(
        "invalid_issue_id",
        format!("{} is not an issue id or a short id.", one_line(input)),
        "Give the number of the issue, for example 123, or its short id, for example MOTH-123.",
    )
}

/// The error for an issue that the token cannot see (exit 21). `input` is
/// the id that the user gave.
pub fn issue_not_found(input: &str) -> Error {
    Error::new(
        Kind::NotFound,
        format!(
            "No issue that the token can see has the id {} (HTTP 404).",
            one_line(input)
        ),
        "Check the id. An issue of another organization also gives 404.",
    )
    .with_code("issue_not_found")
}

/// The issue id of a number or a short id. A short id is a prefix, a dash
/// and the digits, for example `MOTH-123`. The prefix starts with a letter
/// and has letters and digits only. The case does not matter. The server
/// sets the prefix (`MOTHTRAP_ISSUE_PREFIX`) and no API route gives it, so
/// the CLI accepts each prefix.
pub fn parse_issue_id(text: &str) -> Option<u64> {
    let text = text.trim();
    let digits = match text.split_once('-') {
        Some((prefix, digits)) if is_prefix(prefix) => digits,
        Some(_) => return None,
        None => text,
    };
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().filter(|id| *id > 0)
}

/// The prefix of a short id, for example `MOTH` of `MOTH-123`, or `None` for
/// a plain number.
pub fn short_id_prefix(text: &str) -> Option<&str> {
    text.trim().split_once('-').map(|(prefix, _)| prefix)
}

fn is_prefix(text: &str) -> bool {
    let mut characters = text.chars();
    characters.next().is_some_and(|first| first.is_ascii_alphabetic())
        && characters.all(|character| character.is_ascii_alphanumeric())
}

/// The text of a value from the server on one line, for the text output.
/// Event data comes from the monitored app, so each control character
/// becomes a space. A line break or an escape sequence then cannot change
/// the terminal or start a line that looks like the output of the CLI.
pub fn one_line(text: &str) -> String {
    text.chars()
        .map(|character| if character.is_control() { ' ' } else { character })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_issue_id_is_a_number_or_a_short_id() {
        assert_eq!(parse_issue_id("123"), Some(123));
        assert_eq!(parse_issue_id(" 7 "), Some(7));
        assert_eq!(parse_issue_id("MOTH-123"), Some(123));
        assert_eq!(parse_issue_id("moth-123"), Some(123));
        assert_eq!(parse_issue_id("SHOP2-9"), Some(9));
        assert_eq!(parse_issue_id("x-1"), Some(1));
    }

    #[test]
    fn other_text_is_not_an_issue_id() {
        for text in [
            "",
            "0",
            "MOTH-0",
            "MOTH-",
            "-12",
            "12abc",
            "MOTH-12-3",
            "MOTH--1",
            "MOTH-+1",
            "2X-12",
            "MO TH-1",
            "MOTH 12",
            "MOTH-99999999999999999999999",
        ] {
            assert_eq!(parse_issue_id(text), None, "{text:?}");
        }
    }

    #[test]
    fn one_line_replaces_each_control_character() {
        assert_eq!(one_line("a\nb\r\tc\u{1b}[31md"), "a b  c [31md");
    }
}
