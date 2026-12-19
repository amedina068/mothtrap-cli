# mothtrap-cli

`mothtrap` is the client CLI of [Mothtrap](https://github.com/amedina068/mothtrap), the self-hosted error tracker. A developer, a CI job or a coding agent uses it to triage the errors of a Mothtrap instance and to send release data. The CLI will also install agent skills for Claude Code, Codex and Cursor.

## Status

This project is in early development. No release exists yet. The binary has only the `--version` flag. [docs/PLAN.md](docs/PLAN.md) is the plan for v0.1.0.

## Server version

| CLI version | Lowest server version |
|---|---|
| 0.1.x (planned) | v0.7.0 |

CI tests against the server tag in [`.server-ref`](.server-ref). Today this tag is `v0.6.0`. Some planned commands need routes that come in server v0.7.0.

## Two binaries with one name

The Mothtrap server image also has a binary with the name `mothtrap`. The two binaries do different work:

- The server binary runs in the container. It does the administration: `docker exec mothtrap mothtrap token:create`.
- This client binary runs on your computer or in CI. It calls the REST API of an instance with an API token.

## Planned commands

The commands of v0.1.0, from section 3.3 of the plan:

| Group | Commands | Purpose |
|---|---|---|
| `auth` | `login`, `status`, `logout` | Store, show and remove the API token of an instance. |
| `projects` | `list`, `show` | List the projects, or show one project. |
| `issues` | `list`, `show`, `resolve`, `unresolve`, `mute`, `assign`, `comment`, `comments` | Triage the issues of a project. |
| `events` | `list`, `show` | Read the events of an issue. |
| `releases` | `list` | List the releases of a project. |
| `sourcemaps` | `upload`, `list` | Upload source maps for a release from CI. |
| `deploys` | `new` | Record a deploy from CI. |
| `skills` | `list`, `read`, `install`, `status`, `uninstall` | Show the embedded agent skills, or write them to agent folders. |
| `mcp` | `connect` | Print or write the MCP config for Claude Code, Codex and Cursor. |
| `doctor` | | Check the URL, the token, the server version and the project. |
| `api` | | Call any `/api/v1` route with the stored token. |
| `commands` | | Describe each command as JSON. |
| `completion` | | Print the shell completions. |
| `version` | | Print the CLI version and the lowest server version. |

Each command will print one JSON envelope when stdout is not a terminal, or when you add `--json`. The skills install only when you run `mothtrap skills install`.

## Build from source

You need Rust 1.99 or later. `rust-toolchain.toml` selects the toolchain of the checks.

```sh
cargo build --release
./target/release/mothtrap --version
```

## License

MIT. Read [LICENSE](LICENSE).
