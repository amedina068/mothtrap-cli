//! `mothtrap issues mute <ID>...`: mute issues until an unresolve, until a
//! time, or for a duration.
//!
//! The server takes only an end time (`muted_until`). Thus `--for 24h` is
//! the time now plus 24 hours, in UTC. Without `--for` and `--until`, the
//! issue stays muted until a person unresolves it.

use std::time::{SystemTime, UNIX_EPOCH};

use clap::Args;
use serde_json::{Value, json};

use super::change::{self, Change};
use super::{WRITE_ABILITY, one_line, parse_ids};
use crate::commands::{Context, Reply};
use crate::error::{Error, Kind};
use crate::output;
use crate::registry::Meta;

/// The registry entry of `mothtrap issues mute`.
pub const META: Meta = Meta {
    path: &["issues", "mute"],
    examples: &[
        "mothtrap issues mute MOTH-123",
        "mothtrap issues mute MOTH-123 MOTH-124 --for 24h",
        "mothtrap issues mute 41 --until 2026-12-31T09:00:00Z",
    ],
    endpoint: Some(
        "PATCH /api/v1/issues/{issue} with {status: muted, muted_until}, one request for each id. --for becomes muted_until.",
    ),
    ability: Some(WRITE_ABILITY),
    data: "{items[{id, short_id, ok, status, muted_until} | {id, ok, error}]}",
    exit_codes: change::EXIT_CODES,
    writes: true,
    needs_person: false,
};

/// The arguments of `mothtrap issues mute`.
#[derive(Debug, Clone, Args)]
pub struct MuteArgs {
    /// The id or the short id of each issue, for example 123 or MOTH-123.
    #[arg(value_name = "ID|SHORT-ID", required = true, num_args = 1..)]
    pub ids: Vec<String>,

    /// Mute for this time from now: a number and m, h, d or w, for example 30m, 24h, 7d or 2w.
    #[arg(long = "for", value_name = "DURATION", value_parser = parse_duration, conflicts_with = "until")]
    pub duration: Option<u64>,

    /// Mute until this time: an RFC 3339 time, for example 2026-12-31T09:00:00Z, or a date. The time must be after now.
    #[arg(long, value_name = "TIME")]
    pub until: Option<String>,
}

/// Runs the command. The data is `{items}`.
pub async fn run(args: &MuteArgs, context: &Context) -> Result<Reply, Error> {
    let ids = parse_ids(&args.ids)?;
    let until = match (args.duration, &args.until) {
        (Some(seconds), _) => Some(utc_text(now()?.saturating_add(seconds))),
        (None, Some(until)) => Some(until.trim().to_owned()),
        (None, None) => None,
    };
    let client = context.client()?;
    let change = Change {
        body: body(until.as_deref()),
        fields: &["status", "muted_until"],
        describe,
        field_flags: &[],
    };
    change::run(&client, ids, &change, context).await
}

/// The body of each `PATCH`.
fn body(until: Option<&str>) -> Value {
    match until {
        Some(until) => json!({"status": "muted", "muted_until": until}),
        None => json!({"status": "muted"}),
    }
}

fn describe(item: &Value) -> String {
    let status = one_line(&output::cell(&item["status"]));
    match &item["muted_until"] {
        Value::String(until) => format!("{status} until {}", one_line(until)),
        _ => format!("{status} until an unresolve"),
    }
}

/// The seconds of a duration: digits, then `m`, `h`, `d` or `w`.
fn parse_duration(text: &str) -> Result<u64, String> {
    const HELP: &str = "give a number and m, h, d or w, for example 30m, 24h, 7d or 2w";
    let text = text.trim();
    let Some(unit) = text.chars().last() else {
        return Err(HELP.to_owned());
    };
    let unit_seconds = match unit {
        'm' => 60,
        'h' => 3_600,
        'd' => 86_400,
        'w' => 604_800,
        _ => return Err(HELP.to_owned()),
    };
    let digits = &text[..text.len() - unit.len_utf8()];
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(HELP.to_owned());
    }
    let count: u64 = digits.parse().map_err(|_| "the duration is too long".to_owned())?;
    if count == 0 {
        return Err("the duration must be more than 0".to_owned());
    }
    count
        .checked_mul(unit_seconds)
        .ok_or_else(|| "the duration is too long".to_owned())
}

/// The seconds since 1970-01-01 in UTC.
fn now() -> Result<u64, Error> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|time| time.as_secs())
        .map_err(|_| {
            Error::new(
                Kind::Unexpected,
                "The clock of this computer is before 1970.",
                "Set the clock of this computer. Or give the end time with --until.",
            )
        })
}

/// A time in seconds since 1970 as RFC 3339 text in UTC, for example
/// `2026-12-19T10:00:00Z`.
fn utc_text(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

/// The date of a day number since 1970-01-01, in the proleptic Gregorian
/// calendar. This is the `civil_from_days` algorithm of Howard Hinnant.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month as u32, day as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_duration_is_a_number_and_a_unit() {
        assert_eq!(parse_duration("30m"), Ok(1_800));
        assert_eq!(parse_duration("24h"), Ok(86_400));
        assert_eq!(parse_duration(" 7d "), Ok(604_800));
        assert_eq!(parse_duration("2w"), Ok(1_209_600));
        for text in [
            "",
            "h",
            "0h",
            "24",
            "24x",
            "1.5h",
            "-1h",
            "24 h",
            "24hh",
            "99999999999999999999w",
        ] {
            assert!(parse_duration(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn a_time_is_rfc_3339_in_utc() {
        assert_eq!(utc_text(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_text(1_797_638_400), "2026-12-19T00:00:00Z");
        assert_eq!(utc_text(1_797_638_400 + 86_400 + 3_661), "2026-12-20T01:01:01Z");
        assert_eq!(utc_text(1_709_251_199), "2024-02-29T23:59:59Z");
        assert_eq!(utc_text(951_782_400), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn the_body_has_the_end_time_only_when_one_is_given() {
        assert_eq!(body(None), json!({"status": "muted"}));
        assert_eq!(
            body(Some("2026-12-31")),
            json!({"status": "muted", "muted_until": "2026-12-31"})
        );
    }

    #[test]
    fn the_text_names_the_end() {
        assert_eq!(
            describe(&json!({"status": "muted", "muted_until": null})),
            "muted until an unresolve"
        );
        assert_eq!(
            describe(&json!({"status": "muted", "muted_until": "2026-12-31T00:00:00Z"})),
            "muted until 2026-12-31T00:00:00Z"
        );
    }
}
