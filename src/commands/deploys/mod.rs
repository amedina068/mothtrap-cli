//! `mothtrap deploys`: record a deploy of a release.
//!
//! Server slice S3 (server v0.7.0) adds the route
//! `POST /api/v1/projects/{project}/releases/{version}/deploys`. An older
//! server does not have it, and the command exits 33.

pub mod git;
pub mod new;
