//! The only module that writes to stdout.
//!
//! The JSON envelope, the TTY switch and `--fields` come here in a later
//! slice (C2 of docs/PLAN.md). Other modules give their data to this module
//! and never print.

/// Writes one line of text to stdout.
#[expect(clippy::print_stdout, reason = "This module owns stdout.")]
pub fn line(text: &str) {
    println!("{text}");
}
