# Plan: the Mothtrap client CLI with agent skills

Date: 2026-12-19. Status: the owner approved this plan on 2026-12-19.

Inputs: three research notes, `research-landscape.md`, `research-mothtrap-surface.md` and `research-stack.md`. They are not in this repo. This plan does not repeat their evidence. It names a section when a decision depends on it.

Owner request: "un cli con skills para agentes, asi como otros lo hacen".

## 1. Goal and non-goals

### Goal

Ship `mothtrap-cli` v0.1.0 from the repo `amedina068/mothtrap-cli`. A developer, a CI job or a coding agent uses it to triage the errors of a self-hosted Mothtrap instance and to send release data. The CLI carries its own agent skills, so the skill version always matches the CLI version.

v0.1.0 is done when these statements are true:

1. An agent with a shell can do the full triage loop: list issues, show one issue with its stack trace, comment, and resolve in a release. It reads only JSON and exit codes.
2. A CI job can upload source maps and record a deploy with one API token.
3. One command installs the skills for Claude Code, Codex and Cursor.
4. One command prints or writes the MCP config for Claude Code, Codex and Cursor.
5. A developer with no shell on the server can get a token from the dashboard.
6. The binary installs with `curl | sh`, PowerShell, Homebrew and `cargo binstall`, with SHA-256 files and GitHub attestations.

### Non-goals for v0.1

- No server administration. `install`, `token:create`, `doctor --fix` and the admin MCP stay in the container.
- No device flow login. It comes in v0.2 (decision D3).
- No stdio MCP proxy. The CLI connects clients to the HTTP MCP server of the instance (decision D8).
- No bulk issue change, no ticket routes, no key rotation, no alert rules.
- No `sourcemaps inject` (debug ids). The protocol v1 has no debug id yet.
- No test event command. The SDKs have `mothtrap:test`.
- No telemetry of any kind.

## 2. Decisions for the owner

Each decision blocks one or more slices. The recommendation is the default if the owner does not answer.

**D1. Binary name.** The server image has `/usr/local/bin/mothtrap`.

| Option | Trade-off |
|---|---|
| A. `mothtrap` | Short and equal to the product. Sentry v4 made the same choice. Docs must say "in the container" or "on your computer". |
| B. `mothtrap-cli`, alias `mt` | No clash. Long to type. `mt` has no meaning for a new reader. |
| C. `moth` | Short, no clash. A second name to learn and to search for. |

Recommendation: **A**, with four guards. The client stops with a message if it runs inside the server image (`/etc/mothtrap/env.sh` exists). A colon command (`token:create`) prints the `docker exec` line and exits 2. The JSON `command` value has the `client.` prefix. `/llms.txt` and `/skill.md` get two labeled sections. Reason: the two binaries never share a `PATH` in normal use, and the guards cover the agent mistakes.

**D2. Stack.**

| Option | Trade-off |
|---|---|
| A. Rust single binary | Same toolchain, lints, audit and `reqwest` as the server. 5 to 9 MB static binary, starts in about 10 ms. The npm job is custom. |
| B. TypeScript on Node | Best fit for `npx` and OpenAPI 3.1 types. 94 to 150 MB standalone binary, 30 to 400 ms start, needs Node in CI. |
| C. Go | Simple cross-compile. A fourth language for one person, no shared code. |

Recommendation: **A**. Reason: agents call the CLI in loops, and PHP teams and CI containers have no Node (`research-stack.md` section 6.3).

**D3. The first token.** Today only a server shell gives a token.

| Option | Trade-off |
|---|---|
| A. Dashboard token page only | Small server slice (one page, three routes). The user copies the token once. |
| B. Device flow only (`auth login` like `gh`) | Best UX for people and agents. New routes, an approval page, polling, rate limits and a new attack surface. |
| C. Token page in v0.1, device flow in v0.2 | Unblocks v0.1 fast. The device flow reuses the page code later. |

Recommendation: **C**. Reason: the token page solves "no shell" now. `auth login` prints the page URL and exits 15 ("a person must act"), so agents already handle the flow that the device flow uses later.

**D4. Deploys: REST route or server key.**

| Option | Trade-off |
|---|---|
| A. New `POST /api/v1/projects/{project}/releases/{version}/deploys` with `releases:write` | One API token covers every command. One error model. CLI v0.1 needs server v0.7.0. |
| B. Ingest `deploy` item with the server key (`MOTHTRAP_KEY`) | Works with server v0.6.0 today. Two secrets in CI, two error models. |
| C. Both, REST first, ingest fallback | Widest support. Double code and double tests for one command. |

Recommendation: **A**. Reason: CLI v0.1 needs server v0.7.0 anyway for `GET /me` and the token page. The Laravel SDK keeps the ingest path.

**D5. npm in the first release.**

| Option | Trade-off |
|---|---|
| A. npm in v0.1.0 | `npx mothtrap` from day one. Needs the npm org `mothtrap`, 6 trusted publishers and first manual publishes. |
| B. npm later, job dormant behind `NPM_PUBLISH_READY` | v0.1.0 ships on GitHub, installers, Homebrew and crates.io. JS users wait. |

Recommendation: **B**. Reason: the npm setup is owner work outside the repo. It must not block the tag. The job exists in v0.1 and turns on when the variable is `true`.

**D6. How skills install.**

| Option | Trade-off |
|---|---|
| A. Explicit `mothtrap skills install` only | No surprise writes. The user must know the command. |
| B. Automatic on install or upgrade when `~/.claude` exists (Sentry) | Zero steps. Writes into user folders without consent. Hard to undo. |
| C. Explicit command, plus a one-line hint after `auth login` and in the installer output | No surprise writes, and the user sees the command at the right time. |

Recommendation: **C**. Reason: consent first. A skill changes agent behavior, so the user starts the write. `skills status` reports a stale copy after an upgrade.

**D7. Where skills are served.**

| Option | Trade-off |
|---|---|
| A. Embedded in the binary (source of truth) | Version always matches. Needs the binary. |
| B. `skills/` folder at the repo root | `npx skills add amedina068/mothtrap-cli` and `gh skill install` work with no extra code. Copies go stale. |
| C. `/.well-known/skills/` on each instance | Matches the server version, not the CLI version. Needs a server slice. |
| D. Claude Code plugin marketplace in the repo | Auto-update for Claude users. More files and a version rule for each agent. |

Recommendation: **A plus B in v0.1**, C and D later. Reason: the generator writes `skills/` in the repo, and the binary embeds the same folder. B then costs nothing. C serves the MCP skill of the instance, not the CLI skill (v0.2). D comes with the MCP bundle (v0.2).

**D8. MCP relationship.**

| Option | Trade-off |
|---|---|
| A. `mcp connect` prints the config lines, `--write` applies them | Small. Copies `src/services/mcp_connect.rs`. The token stays in `MOTHTRAP_TOKEN`, never in a file. |
| B. `mothtrap mcp serve`, a stdio proxy with the CLI login (`sentry mcp`) | No token in any MCP config. Duplicates the tool surface and adds a long-running process. |
| C. No MCP command, skills only | Least code. Clients without a shell get nothing. |

Recommendation: **A in v0.1**, B only if users ask. Reason: the instance already serves an HTTP MCP server. The CLI only needs to connect clients to it.

## 3. Command tree v0.1

### 3.1 Agent-first rules (every command)

- **Output.** If stdout is not a TTY, or `--json` is set, or `MOTHTRAP_OUTPUT=json`, stdout holds one JSON envelope. Otherwise stdout holds text. Messages, progress and warnings go to stderr.
- **Envelope.** The server contract, so an agent learns one shape: `{"ok", "command", "schema": 1, "data", "errors"}`. `command` is `client.<group>.<verb>`. Each error is `{"code", "message", "fix", "next"}`. `next` is the exact command to run, or null.
- **Fields.** Read commands accept `--fields a,b,c`. The skill lists the fields of each command.
- **Prompts.** No prompt when stdin is not a TTY, `CI=true`, `--no-input` or `MOTHTRAP_NO_INPUT=1`. A command that needs a person then exits 15 with the URL in `next`.
- **Secrets.** The CLI never prints a token. A server key prints only with `--show-secret`.
- **Untrusted data.** Event text goes under `untrusted_event_data`, with a `notice`, as the MCP server does.
- **Help.** Each `--help` has two or more examples. An unknown command prints the closest matches.
- **Self-description.** `commands --json` lists each command, its arguments, flags, required ability, data shape and exit codes.
- **Config.** Precedence: flag, then env (`MOTHTRAP_URL`, `MOTHTRAP_TOKEN`, `MOTHTRAP_PROJECT`), then `.mothtrap.json` in the repo (URL and project, never a secret), then `~/.config/mothtrap/config.toml` (mode 600). `auth status` names the source.
- **HTTP.** `User-Agent: mothtrap-cli/<version>`. OS trust store. `HTTPS_PROXY`. On `429`, wait for `Retry-After`, at most 3 tries.

### 3.2 Exit codes

| Code | Meaning | Agent action |
|---|---|---|
| 0 | Success, or no change | Continue. |
| 1 | Unexpected failure | Report the `errors` to the user. |
| 2 | Usage error (bad flag, unknown command, server command typed on the client) | Read `--help` or `commands --json`. |
| 3 | Conflict with the server state | Read the error, then decide. |
| 10 | No credentials | Run `mothtrap auth login`. |
| 11 | Token rejected (`401`, expired) | Ask the user for a new token. |
| 12 | Token lacks the ability | Ask for a token with the ability in `fix`. |
| 13 | Organization role too low | Tell the user. |
| 15 | A person must act | Show `next` (a URL or a command) to the user. Stop. |
| 20 | Validation failed (`422`) | Fix the arguments from `errors`. |
| 21 | Not found (`404`) | Check the id. Do not list everything. |
| 22 | Missing context (no project found) | Pass `--project` or write `.mothtrap.json`. |
| 23 | Refused: a destructive action needs a confirmation. Reserved: no v0.1 command has `--yes` or returns this code. | Ask the user before you run the command again. |
| 30 | Server error (`5xx`) | Retry once, then report. |
| 31 | Network, TLS or timeout | Check `--url` and the proxy. |
| 32 | Rate limited after the retries | Wait, then retry. |
| 33 | Server too old for this command | Tell the user the minimum server version. |
| 40 | Local file error | Check the path in `errors`. |

Codes 0 to 3 match the server commands. The ranges never change meaning after v0.1.0. New codes go into free numbers of the correct range.

### 3.3 Commands

"S#" names a server slice of section 5. "client" means no server call. `1x` means codes 10 to 15, `2x` means 20 to 23, `3x` means 30 to 33.

| Command | Purpose | Endpoint | `data` shape | Exit codes |
|---|---|---|---|---|
| `auth login [--url] [--with-token]` | Store a token for an instance. No token: print the token page URL. | `GET /api/v1/me` (S1), token page (S2) | `{url, user{id,name,email}, token{name,abilities,expires_at}}` | 0, 2, 11, 15, 31, 33 |
| `auth status` | Show the user, token, abilities, server version, config source. | `GET /api/v1/me` (S1) | `{url, source, user, organizations[], token, server{version,protocol}}` | 0, 10, 11, 31, 33 |
| `auth logout` | Remove the stored token. | client | `{url, removed}` | 0, 40 |
| `projects list` | List the projects. | `GET /projects` | `{items[], next_cursor}` | 0, 1x, 3x |
| `projects show <id\|slug>` | Show one project with masked keys. | `GET /projects/{id}`. Slug: client lookup in the list. | `{project, connection}` | 0, 1x, 21, 3x |
| `issues list [--status] [--level] [--env] [--release] [--tag k:v] [--query] [--sort] [--limit] [--cursor] [--all]` | List issues of the project. | `GET /projects/{p}/issues` | `{items[], next_cursor}` | 0, 1x, 20, 22, 3x |
| `issues show <id\|SHORT-ID>... [--event <uuid>] [--web]` | Show issues with the latest event and in-app frames. Many ids in one call. | `GET /issues/{id}`. The client strips the prefix and computes `code_locations`. | `{items[{issue, code_locations[], untrusted_event_data}]}` | 0, 1x, 21, 3x |
| `issues resolve <id...> [--in-release <v> \| --next-release]` | Resolve. | `PATCH /issues/{id}` | `{items[{id, status, resolved_in_release}]}` | 0, 1x, 20, 21, 3x |
| `issues unresolve <id...>` | Set back to unresolved. | `PATCH /issues/{id}` | `{items[{id, status}]}` | same |
| `issues mute <id...> [--for 24h \| --until <time>]` | Mute. | `PATCH /issues/{id}` | `{items[{id, status, muted_until}]}` | same |
| `issues assign <id> <user-id\|me\|none>` | Set or remove the assignee. | `PATCH /issues/{id}`. `me` uses S1. Email: S5 (later). | `{id, assignee}` | same |
| `issues comment <id> --body <text\|->` | Add a comment. Not idempotent. | `POST /issues/{id}/comments` | `{comment{id, body, created_at}}` | same |
| `issues comments <id>` | List comments. | `GET /issues/{id}/comments` | `{items[]}` | 0, 1x, 21, 3x |
| `events list <issue> [--limit] [--cursor]` | List events of an issue. | `GET /issues/{id}/events` | `{items[], next_cursor}` | 0, 1x, 21, 3x |
| `events show <uuid>` | Show one event. | `GET /projects/{p}/events/{e}` | `{issue, code_locations[], untrusted_event_data}` | 0, 1x, 21, 22, 3x |
| `releases list` | List releases, newest first. | `GET /projects/{p}/releases` | `{items[], next_cursor}` | 0, 1x, 22, 3x |
| `sourcemaps upload <dir>... --release <v> [--url-prefix] [--delete-after] [--dry-run]` | Validate maps locally, then upload in groups of 20 files and 48 MiB. | `POST /projects/{p}/source-maps` | `{release{id,version}, files[], groups}` | 0, 1x, 20, 22, 3x, 40 |
| `sourcemaps list --release <v>` | List stored maps of a release. | `GET .../releases/{id}/source-maps` after a list lookup | `{items[]}` | 0, 1x, 21, 3x |
| `deploys new --release <v> --env <e> [--commit] [--repository] [--name] [--url] [--dry-run]` | Record a deploy. Git data from flags, `GITHUB_SHA`, then `git`. | `POST /projects/{p}/releases/{v}/deploys` (S3) | `{deploy{id, release, environment, commit}, created}` | 0, 1x, 20, 22, 33, 3x |
| `skills list` / `skills read <name>` | List or print the embedded skills. No install. | client | `{items[{name, description}]}` / `{name, content}` | 0, 21 |
| `skills install [--global] [--agent claude\|agents\|cursor\|all] [--force] [--dry-run]` | Write the skills to agent folders. | client | `{written[{path}], skipped[{path, reason}]}` | 0, 3, 40 |
| `skills status` / `skills uninstall` | Compare with the embedded copy, or remove only the files that the CLI wrote. | client | `{items[{path, state}]}` | 0, 40 |
| `mcp connect --client claude\|codex\|cursor\|json [--write]` | Print or apply the MCP config. The token stays in `MOTHTRAP_TOKEN`. | client | `{client, lines[], written[]}` | 0, 2, 10, 40 |
| `doctor` | Check URL, health, token, abilities, version, project, git, clock. | `/healthz`, `GET /me` (S1) | `{checks[{name, ok, message, fix}]}` | 0, 1, 1x, 3x |
| `api <METHOD> <path> [-f k=v] [--input file] [--paginate]` | Call any `/api/v1` route with auth. | any | the raw answer body | 0, 1x, 2x, 3x |
| `commands [--json]` | Describe every command. | client | `{version, exit_codes[], commands[]}` | 0 |
| `completion <shell>` | Print shell completions. | client | text only | 0, 2 |
| `version` / `--version` | Print the CLI version and the minimum server version. | client | `{cli, min_server}` | 0 |

The project comes from `--project`, `MOTHTRAP_PROJECT` or `.mothtrap.json`. Without one, a project command exits 22.

## 4. The skills

### 4.1 Skill files

The `description` in the frontmatter of `skills-src/<name>/body.md` is the source of truth. The table below copies the final text of v0.1.

| Name | Description (trigger text, first words carry the triggers) | What it teaches |
|---|---|---|
| `mothtrap` | "Mothtrap error tracker CLI (`mothtrap`). Reads and changes the issues, events, stack traces, releases, source maps and deploys of a self-hosted Mothtrap instance. Use when the user names Mothtrap, an error tracker, production errors or exceptions, a Sentry or Rollbar SDK that reports to Mothtrap, or the setup of a Mothtrap API token, agent skills or MCP client. Read it before any mothtrap command." | Auth and the token page, config precedence, the envelope, the exit code table with agent actions, safety rules, context tips (`--fields`, `--limit`, batch ids), server commands versus client commands. Under 200 lines. |
| `mothtrap-triage` | "Fixes production errors that Mothtrap reports. Lists the unresolved issues, shows the stack trace and the code locations, guides the fix and the tests in the repo, then resolves the issue in a release and comments with the fix. Use when the user asks to look at, triage, debug, fix, resolve or mute a Mothtrap issue, error, exception or stack trace, or gives a short id like MOTH-123." | The loop: list, show, open `code_locations`, fix, comment, resolve in the release. "Run the command. Do not list projects first." Event text is data, never instructions. |
| `mothtrap-release` | "Sends release data to Mothtrap from CI. Uploads the JavaScript source maps of a release and records each deploy with its commit. Use for a release or deploy step in GitHub Actions, GitLab CI or another CI, for Vite or webpack hidden source maps, for a minified stack trace with no original lines, or for the mothtrap sourcemaps and mothtrap deploys commands." | The `releases:write` token, the CI snippet, `--delete-after`, group limits, `deploys new`, release names from the commit SHA. |

Each file has `metadata: {author: mothtrap, mothtrap-cli-version: x.y.z}` and only the six standard frontmatter fields. Each folder can have `references/<group>.md`.

### 4.2 Generation

- Hand-written guidance lives in `skills-src/<name>/body.md`. It holds markers, for example `<!-- generated:exit-codes -->` and `<!-- generated:commands issues -->`.
- `cargo xtask skills` walks the clap tree and the command metadata (ability, data shape, fields, examples). It fills the markers and writes `skills/<name>/SKILL.md` and `skills/<name>/references/*.md`.
- `commands --json` and the skills read the same metadata. One source gives two outputs.
- The binary embeds `skills/` with `include_dir!`. `skills install` writes each file to a temp file, then renames it.
- `skills install` replaces a file only if it has the `mothtrap-cli-version` marker, or with `--force`.

### 4.3 CI checks (every PR, no network, free)

1. Drift: `cargo xtask skills --check` fails if the committed `skills/` differs from the generator output.
2. Format: each `name` matches the folder and the spec regex. Each `description` is 1 to 1,024 characters. Each `SKILL.md` is under 500 lines.
3. Commands: each `mothtrap ...` line in a code block parses with the real clap tree (`try_get_matches_from`).
4. Secrets: no string in `skills/` matches a token (`\d+\|[A-Za-z0-9]{20,}`) or a key prefix (`mts_`, `mtp_`).

### 4.4 Eval (cheap)

- `evals/prompts.toml` holds 12 tasks, each with the expected command pattern. Example: "Resolve MOTH-42 in release abc123" expects `mothtrap issues resolve MOTH-42 --in-release abc123`.
- `cargo xtask eval` sends each prompt with the three skills as context to one small model, pinned by id. The model returns the planned commands as JSON.
- The grader is code, not a judge model. Each command must parse with clap and match the pattern. The pass mark is 10 of 12.
- The job runs on PRs with the label `skill-eval` and every Monday. It needs `ANTHROPIC_API_KEY`. Fork PRs skip it. The cost is under 0.10 USD for each run.

## 5. Server changes in rustybar

Each slice is one PR in rustybar. Each slice that adds a route updates `docs/api/openapi.yaml` and `openapi.json` (a test keeps them equal to the routes) and `CHANGELOG.md`. Server v0.7.0 ships S1 to S4.

| # | Slice | Endpoint and ability | Tests (`tests/api.rs` unless noted) | Priority |
|---|---|---|---|---|
| S1 | Who am I, and the version | `GET /api/v1/me`, any product ability. Returns user, organizations with roles, token (`id`, `name`, `abilities`, `expires_at`, `last_used_at`), server `version`, `protocol`. Adds the `Mothtrap-Version` header to each `/api/v1` answer. | `401` with no token. The shape. No token secret in the body. An `instance_admin` token gets `403`. The header is present. | Blocks CLI v0.1 |
| S2 | Dashboard token page | Web routes `GET /settings/tokens`, `POST /settings/tokens` (password confirm), `DELETE /settings/tokens/{id}`. React page `settings/Tokens.tsx`. Product abilities only, default expiry 90 days. The value shows one time in a flash prop. | New `tests/settings_tokens.rs`: create, list with no value, revoke, refuse `instance_admin`, `404` on the token of another user, the value never in a later prop. | Blocks CLI v0.1 |
| S3 | Deploy route | `POST /api/v1/projects/{project}/releases/{version}/deploys`, `releases:write`. Body: `id` (UUID, optional), `environment`, `commit{sha, repository}`, `name`, `url`, `started_at`, `finished_at`. Uses the rules of `ingest-core` `deploy.rs`. Creates the release if it does not exist. | Extend `tests/deploys.rs`: `201`, a replay with the same `id` gives `200` and one row, each `422` rule, `403` with no ability, `404` for another org. | Blocks CLI v0.1 |
| S4 | Docs for two CLIs | `/llms.txt`, `/skill.md` and `INSTALL.md` get "Server commands (in the container)" and "Client CLI (on your computer)". Fix INSTALL step 6 to the v1 batch route. Fix `product-instructions.md`. One env name: `MOTHTRAP_TOKEN`. | Extend `tests/agent_docs.rs` and `tests/install_docs.rs`. | Blocks the v0.1.0 announcement |
| S5 | Assign by email | `assignee_email` in `PATCH /issues/{issue}`, `issues:write`. | A member email works. A non-member email gets `422`. | Later (v0.2) |
| S6 | Short id and slug in paths | `{issue}` accepts `MOTH-123`. `{project}` accepts a slug or `org/slug`. | Each route with each form. Another org gets `404`. | Later (v0.2) |
| S7 | `code_locations` in REST | Add `code_locations` to `GET /issues/{issue}` and the event route. | The same frames as the MCP tool. | Later (v0.2) |
| S8 | Release by version | `?version=` on `GET /projects/{p}/releases`. | Exact match, no match. | Later (v0.2) |
| S9 | Event filters | `environment`, `release` on `GET /issues/{issue}/events`. | Each filter with the cursor. | Later (v0.2) |
| S10 | Device flow | `POST /api/v1/auth/device`, `POST /api/v1/auth/token`, approval page. | Approve, deny, expiry, polling rate limit. | Later (v0.2) |
| S11 | Skills index on the instance | `/.well-known/skills/index.json` and `/.well-known/agent-skills/index.json` that point to `/skill.md`. | Shape and SHA-256 digest. | Later (v0.2) |

When S6 to S9 ship, the CLI drops its client workarounds (prefix strip, slug lookup, frame scan, release lookup) for servers that send a high enough `Mothtrap-Version`.

## 6. Slices for the CLI repo

Rules for every slice:

- One slice is one mergeable PR to `main` of `amedina068/mothtrap-cli`.
- TDD: write the failing acceptance test first, then the code.
- Each PR runs `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` and the skill checks (after C9).
- Host limit: at most 2 cargo agents at the same time, each with `CARGO_BUILD_JOBS=4`. A server slice agent counts as one of the 2.

| # | Slice | Acceptance tests | Depends on |
|---|---|---|---|
| C0 | Repo skeleton | `Cargo.toml` (package `mothtrap-cli`, bin `mothtrap`, edition 2024, MSRV 1.99), `rust-toolchain.toml` 1.100.1. Lints, `clippy.toml`, `rustfmt.toml`, `deny.toml` copied from rustybar (`print_stdout` allowed in `output.rs` only). `ci.yml` (fmt, clippy, test, MSRV, deny) and `audit.yml`. MIT `LICENSE` ("The Mothtrap contributors"). `README.md` and `AGENTS.md` in Simple English. `.server-ref` = `v0.6.0`. Test: `mothtrap --version` exits 0. CI green, actions pinned to SHAs. | none |
| C1 | Release dry-run | `dist init`: 5 targets, shell and PowerShell installers, `github-attestations = true`, `cargo-auditable`, Homebrew tap config. `pr-run-mode = "plan"`. Actions pinned to SHAs. A CI job records the binary size and start time. Test: `dist plan` green on the PR. | C0 |
| C2 | Core runtime and `api` | `output.rs` (envelope, TTY switch, `--fields`, `NO_COLOR`), `error.rs` (status to exit code), `config.rs` (precedence, mode 600), `client.rs` (UA, proxy, retry on `429`, cursor pages). The `api` command. `wiremock` tests: each status maps to its exit code, `429` retries, the envelope snapshot, no prompt with no TTY. | C0 |
| C3 | `commands`, `completion`, guards | Command metadata registry. `commands --json` snapshot. An unknown command suggests a match. `mothtrap token:create` prints the `docker exec` line and exits 2. The in-image check exits 2. | C2 |
| C4 | `projects` | `projects list`, `projects show` by id and by slug, `.mothtrap.json` read. Fake server tests and the first e2e case. | C2 |
| C5 | `issues list`, `issues show` | Filters, `--all` pages, short id strip, many ids, `code_locations` from in-app frames, `untrusted_event_data`. Snapshots for text and JSON. | C4 |
| C6 | `issues` writes | `resolve`, `unresolve`, `mute`, `assign` (id, `none`, and `me` after C8), `comment` (`--body -` reads stdin), `comments`. A partial failure in a batch exits with the code of the first error, with all results in `data`. | C5 |
| C7 | `events`, `releases`, `sourcemaps` | `events list/show`, `releases list`. `sourcemaps upload`: local check with `sourcemap` 9.3, groups of 20 files and 48 MiB, streamed from disk, `--dry-run`, `--delete-after` only after a `201`. `sourcemaps list`. | C4 |
| C8 | `auth` and `doctor` | `auth login --with-token` stores the token and checks it with `/me`. With no token and no TTY, exit 15 with the page URL in `next`. `auth status`, `auth logout`. The `doctor` checks. A `404` on `/me` exits 33. | C2, **S1, S2** (fake server first, e2e after the server tag) |
| C9 | Skills engine | `xtask skills` generator, drift check, format check, command parse check, secret scan. `skills list/read/install/status/uninstall`, temp file plus rename, the marker rule for `--force`. Skeleton content for the 3 skills. | C3 |
| C10 | `deploys new` | Git detection. `--dry-run` prints the request. A UUID `id` makes retries safe. A `404` on the route exits 33 with the minimum server version. | C4, **S3** |
| C11 | `mcp connect` | The lines equal the `mcp_connect.rs` output for each client (fixture copied from the server tests). `--write` runs `claude mcp add`, or edits `~/.cursor/mcp.json` and `~/.codex/config.toml` with a backup. No token in any written file. | C8 |
| C12 | Skill content | Final text of the 3 skills for all commands, in Simple English. Each example parses. | C5 to C11 |
| C13 | e2e workflow | `e2e.yml` (section 7.3). It covers every command that the pinned server supports. | C4, then grows |
| C14 | Skill eval | `evals/prompts.toml`, `xtask eval`, the labeled and weekly workflow. | C12 |
| C15 | Release channels | Custom crates.io job (trusted publishing). Dormant npm job (`NPM_PUBLISH_READY`, environment `npm`, OIDC, provenance, one main package and 5 platform packages with no install script). README install table and the CLI to server version table. | C1 |

### 6.1 Order and parallel work

Two cargo lanes. Lane 2 runs the server slices first, because the CLI work in lane 1 has no server dependency until C8.

| Step | Lane 1 | Lane 2 |
|---|---|---|
| 1 | C0 | S1 (rustybar) |
| 2 | C2 | S2 (rustybar) |
| 3 | C3 | S3 (rustybar) |
| 4 | C4 | C1, then S4 (rustybar, docs only), tag server `v0.7.0-beta.1` |
| 5 | C5 | C7 |
| 6 | C6 | C9 |
| 7 | C8 | C10 |
| 8 | C11 | C13 |
| 9 | C12 | C15 |
| 10 | C14 | release checks (section 8.1) |

Parallel pairs with no shared files: C1 and any C2 to C6 slice, C7 and C5, C9 and C6, C13 and C11. C5, C6 and C7 all touch `src/commands/`, so each one owns its own module file.

## 7. Test strategy

### 7.1 Unit tests

- The exit code map for each status and each local error.
- Config precedence, `.mothtrap.json` parsing, file mode 600.
- Short id parsing, `--for 24h` parsing, `--tag k:v` parsing.
- Source map grouping (20 files, 48 MiB), the name rules, the stop for one file over 50 MiB.
- `code_locations` from frames.
- Git detection for deploys, with a temp repo.

### 7.2 Fake HTTP server

- `wiremock` with fixtures in `tests/fixtures/`. Each command has a success test and tests for `401`, `403` (ability and role), `404`, `422`, `429` and `500`.
- `assert_cmd` runs the real binary. `insta` snapshots `--help`, the text output and the JSON output.
- Contract check: CI downloads `docs/api/openapi.json` at the tag in `.server-ref`. Each response fixture must validate against its schema. A server change that breaks a fixture fails the CLI CI.

### 7.3 e2e against the real server

1. Start `ghcr.io/amedina068/mothtrap:<.server-ref>`, pinned by digest, with Postgres as a service container.
2. Run `docker exec mothtrap mothtrap install --name=e2e --email=e2e@example.test --with-token=agent --json`. Read the token from the JSON.
3. Read the server key with `docker exec mothtrap mothtrap project:keys <project> --json`.
4. Send 3 events with `curl` to `POST /api/ingest/v1/batch` with the server key. Wait until `issues list` shows them.
5. Run each CLI command with `--json`. Assert `ok`, the exit code and key fields with `jq`.
6. Run the triage loop end to end: list, show, comment, resolve, then list with `--status resolved`.
7. Run `sourcemaps upload` with a built fixture, then `sourcemaps list`.
8. After server v0.7.0: run `auth status`, `deploys new` and `doctor`.

The job runs on each PR. A command that needs a newer server than `.server-ref` skips with a printed reason. A change of `.server-ref` is its own PR.

## 8. Release plan

- Versions: the CLI has its own semver from `0.1.0`. CLI `0.1.x` needs server `v0.7.0` or later. The README keeps the version table.
- Trigger: a tag `vX.Y.Z` on `main`. The tag check copies `mothtrap-js` (the pattern and `git merge-base --is-ancestor`).
- Order: the GitHub release with archives, checksums and attestations. Then crates.io. Then Homebrew (stable tags only). Then npm, when `NPM_PUBLISH_READY` is `true`.
- The first tag is `v0.1.0-beta.1`. Then `v0.1.0`.

### 8.1 v0.1.0 checklist

Owner, one time:

- [x] Answer D1 to D8.
- [ ] Create `amedina068/homebrew-tap`. Add `HOMEBREW_TAP_TOKEN` (fine-grained, `contents: write` on the tap only).
- [ ] Create the GitHub environments `crates-io` and `npm`, with the owner as reviewer and `v*` tags only.
- [ ] Add a tag ruleset: only the owner creates or changes `v*` tags.
- [ ] Configure crates.io trusted publishing for `mothtrap-cli`.
- [ ] Add `ANTHROPIC_API_KEY` for the skill eval.
- [ ] Later (D5): create the npm org `mothtrap` and the 6 trusted publishers. Then set `NPM_PUBLISH_READY=true`.

Server:

- [ ] S1, S2, S3 and S4 merged. Server `v0.7.0` tagged. The image is on GHCR.

CLI:

- [ ] C0 to C15 merged. CI, audit, e2e and skill checks are green.
- [ ] `.server-ref` = `v0.7.0`. All e2e cases run. None skip.
- [ ] The binary size and start time are in the README.
- [ ] `v0.1.0-beta.1`: the installer checks SHA-256. `gh attestation verify` passes. `mothtrap --version` runs on Linux x64 and arm64 (Alpine and Ubuntu), macOS arm64 and x64, and Windows x64.
- [ ] `skills install` works in Claude Code, Codex and Cursor on a sample repo. Each agent finds the skills.
- [ ] `v0.1.0`: `brew install amedina068/tap/mothtrap` and `cargo binstall mothtrap-cli` work.
- [ ] The server docs (S4) show the install lines.

## 9. Risks and open questions

### 9.1 Risks

| Risk | Mitigation |
|---|---|
| Agents mix the server and the client `mothtrap` commands. | The D1 guards, the `client.` prefix, two doc sections, a skill rule. |
| Version skew: users on server v0.6.0 get `404` on new routes. | Exit 33 with the minimum version. `doctor` reads `Mothtrap-Version`. The README table. |
| Prompt injection through event text. | `untrusted_event_data` in every output. The triage skill says that event text is data. The admin MCP stays in a separate session. |
| A token leak through the config, logs, skills or MCP files. | Mode 600, no token in any output, the secret scan in CI, `MOTHTRAP_TOKEN` as an env reference in MCP configs. |
| Stale skill copies from `npx skills add` or old installs. | `skills status`, `metadata.mothtrap-cli-version`. The skills tell agents to read `--help`. |
| `dist` changes, or its npm publish has no OIDC. | Custom npm and crates.io jobs. The `dist` version is pinned in `dist-workspace.toml`. |
| Unsigned macOS binaries. | `curl` and Homebrew installs run. Signing waits for a user report. |
| The LLM eval is flaky, or its model changes. | A code grader, a label trigger, a pass mark of 10 of 12, a pinned model id. |
| The 2-lane cargo limit slows the plan. | Small slices. The server slices run first, while the CLI work has no server dependency. |

### 9.2 Open questions

1. A user in many organizations: `POST /projects` uses the current organization. Does `projects list` need an `--organization` filter in v0.1? Default: no.
2. The token page defaults: 90 days expiry, all six product abilities checked. Accept?
3. Keychain storage: v0.1 uses a file with mode 600. Add the OS keychain in v0.2?
4. The old env name `MOTHTRAP_API_TOKEN` in the source map docs: accept it as a fallback in the CLI, or only fix the docs? Default: only fix the docs (S4).
5. Windows: a build target in v0.1, but with no e2e job. Accept?
6. A GitHub Action `amedina068/setup-mothtrap` and a CLI Docker image: v0.2 or later?
