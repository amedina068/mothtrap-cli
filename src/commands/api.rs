//! `mothtrap api <METHOD> <PATH>`: a raw call to any `/api/v1` route with the
//! stored token. The `data` of the envelope is the answer body of the server.

use std::fs;
use std::io::{self, Read};

use clap::Args;
use reqwest::Method;
use serde_json::Value;

use super::Context;
use crate::client::{NOT_A_LIST, api_path};
use crate::error::{Error, Kind};
use crate::registry::Meta;

/// The registry entry of `mothtrap api`.
pub const META: Meta = Meta {
    path: &["api"],
    examples: &[
        "mothtrap api GET /projects",
        "mothtrap api GET '/projects/1/issues?status=all' --paginate",
        "mothtrap api PATCH /issues/42 -d '{\"status\":\"resolved\"}'",
        "mothtrap api POST /issues/42/comments -d @comment.json",
        "echo '{\"body\":\"Fixed.\"}' | mothtrap api POST /issues/42/comments -d -",
    ],
    endpoint: Some("any /api/v1 route"),
    // The route decides the ability, so the entry names none.
    ability: None,
    data: "the answer body of the server, or one list of all the items with --paginate",
    exit_codes: &[
        Kind::Unexpected,
        Kind::Usage,
        Kind::Conflict,
        Kind::NoCredentials,
        Kind::TokenRejected,
        Kind::MissingAbility,
        Kind::RoleTooLow,
        Kind::Validation,
        Kind::NotFound,
        Kind::Server,
        Kind::Network,
        Kind::RateLimited,
        Kind::LocalFile,
    ],
    writes: true,
    needs_person: false,
};

/// The arguments of `mothtrap api`.
#[derive(Debug, Clone, Args)]
pub struct ApiArgs {
    /// The HTTP method: GET, POST, PUT, PATCH or DELETE.
    #[arg(value_name = "METHOD")]
    pub method: String,

    /// The path under /api/v1, for example /projects. It can have a query.
    #[arg(value_name = "PATH")]
    pub path: String,

    /// The JSON body: the JSON text, @FILE to read a file, or - to read stdin.
    #[arg(short = 'd', long, value_name = "JSON|@FILE|-")]
    pub data: Option<String>,

    /// Follow the cursor of each page and return all the items in one data list. GET only.
    #[arg(long)]
    pub paginate: bool,
}

/// Runs the command and returns the `data` of the envelope.
pub async fn run(args: &ApiArgs, context: &Context) -> Result<Value, Error> {
    let method = parse_method(&args.method)?;
    let path = api_path(&args.path)?;
    if args.paginate && method != Method::GET {
        return Err(Error::usage(
            "invalid_flag",
            "--paginate works only with GET.",
            "Remove --paginate, or use GET.",
        ));
    }
    let body = args.data.as_deref().map(read_data).transpose()?;

    let client = context.client()?;
    if args.paginate {
        client
            .pages(&path)?
            .collect()
            .await
            .map_err(|error| match error.code() {
                NOT_A_LIST => Error::usage(
                    NOT_A_LIST,
                    error.message(),
                    "Use --paginate only with a list route, for example /projects.",
                ),
                _ => error,
            })
    } else {
        Ok(client.send(method, &path, body.as_ref()).await?.json())
    }
}

fn parse_method(text: &str) -> Result<Method, Error> {
    match text.to_ascii_uppercase().as_str() {
        "GET" => Ok(Method::GET),
        "POST" => Ok(Method::POST),
        "PUT" => Ok(Method::PUT),
        "PATCH" => Ok(Method::PATCH),
        "DELETE" => Ok(Method::DELETE),
        _ => Err(Error::usage(
            "invalid_method",
            format!("{text} is not a method that the API uses."),
            "Use GET, POST, PUT, PATCH or DELETE.",
        )),
    }
}

/// Reads the `--data` value: JSON text, `@file` or `-` for stdin.
fn read_data(value: &str) -> Result<Value, Error> {
    let (text, origin) = if value == "-" {
        let mut text = String::new();
        io::stdin().read_to_string(&mut text).map_err(|error| {
            Error::file(
                "file_error",
                format!("Cannot read the data from stdin ({error})."),
                "Send UTF-8 JSON on stdin.",
            )
        })?;
        (text, "stdin".to_owned())
    } else if let Some(path) = value.strip_prefix('@') {
        let text = fs::read_to_string(path).map_err(|error| {
            Error::file(
                "file_error",
                format!("Cannot read the data file {path} ({error})."),
                "Check the path after @.",
            )
        })?;
        (text, path.to_owned())
    } else {
        (value.to_owned(), "--data".to_owned())
    };

    serde_json::from_str(&text).map_err(|error| {
        Error::usage(
            "invalid_data",
            format!("The data from {origin} is not valid JSON ({error})."),
            "Give a JSON value, for example -d '{\"status\":\"resolved\"}'.",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_method_is_case_insensitive() {
        assert_eq!(parse_method("patch").expect("a method"), Method::PATCH);
        assert_eq!(parse_method("HEAD").expect_err("not allowed").exit_code(), 2);
    }

    #[test]
    fn data_is_json_text_or_a_file() {
        assert_eq!(read_data(r#"{"a":1}"#).expect("JSON"), serde_json::json!({"a": 1}));
        assert_eq!(read_data("a=1").expect_err("not JSON").exit_code(), 2);
        assert_eq!(read_data("@/no/such/file").expect_err("no file").exit_code(), 40);

        let dir = tempfile::tempdir().expect("a temp dir");
        let file = dir.path().join("body.json");
        fs::write(&file, "[1, 2]").expect("write");
        assert_eq!(
            read_data(&format!("@{}", file.display())).expect("JSON"),
            serde_json::json!([1, 2])
        );
    }
}
