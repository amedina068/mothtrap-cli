//! `mothtrap events`: list the events of an issue, or show one event.
//!
//! The routes need the `issues:read` ability, as the issue routes do.

pub mod list;
pub mod show;

pub use crate::commands::issues::ABILITY;
