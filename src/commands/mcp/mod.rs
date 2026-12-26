//! `mothtrap mcp`: connect an MCP client to the MCP server of the instance
//! (decision D8 of docs/PLAN.md).
//!
//! The instance serves its MCP server at `/mcp` over HTTP, with the API
//! token as a Bearer token. `mcp connect` prints the config of each client,
//! and `--write` applies it. Each client reads the token from an env
//! variable. No file that the CLI writes holds the token.

pub mod connect;
pub mod lines;
pub mod write;
