//! `mothtrap projects`: list the projects, or show one project.
//!
//! Server v0.6.0 takes only a numeric id in `/projects/{project}`. Thus
//! `projects show` finds the id of a slug in the project list. Server slice S6
//! adds slugs in the paths. Then the CLI can drop the lookup for a server that
//! supports it.

pub mod list;
pub mod show;

/// The ability of each route of this group.
pub const ABILITY: &str = "projects:read";

/// The command that lists the projects. `next` names it when a project is not found.
pub const LIST_COMMAND: &str = "mothtrap projects list";
