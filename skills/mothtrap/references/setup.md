# Setup details

The facts of mothtrap-cli 0.2.1 for the login, the settings, `doctor`, the agent skills and the MCP clients. The `SKILL.md` of the `mothtrap` skill has the setup steps.

## Install the CLI

Each release has a shell installer, a PowerShell installer and a Homebrew formula. The installers put the binary in `~/.cargo/bin`.

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/amedina068/mothtrap-cli/releases/download/v0.2.1/mothtrap-cli-installer.sh | sh
mothtrap --version
```

The server image has a binary with the same name. Run the client on your computer or in CI, not in the server container. In the server image, the client exits 2.

## The device login

On server v0.8.0 or later, `mothtrap auth login --url <URL>` in a terminal starts the device login. The CLI shows a code and the approval page on stderr, and opens the page in a browser. A person logs in to the dashboard, makes sure that the page shows the same code, and approves the login. Then the CLI stores the token.

- The token name is `mothtrap-cli on <host name>`. `--name` gives another name.
- The token gets each product ability but `issues:delete`. `--abilities issues:read,issues:write` gives fewer abilities.
- The CLI does not open a browser with `--no-browser`, in CI, over SSH, or on Linux with no display.
- With no terminal, `auth login` does not start the device login. `--device` starts it. The code and the page go to stderr, in JSON mode as one line with `"event": "device_code"`.
- An agent does not run the device login. A person must approve it, and the command waits up to 10 minutes.

## The API token

A person creates an API token on the dashboard page **API tokens**, at `<url>/settings/tokens`. Server v0.7.0 and later have this page. The token has abilities. Each command needs one ability:

| Ability | Commands |
|---|---|
| `projects:read` | `projects list`, `projects show` |
| `issues:read` | `issues list`, `issues show`, `issues comments`, `events list`, `events show` |
| `issues:write` | `issues resolve`, `issues unresolve`, `issues mute`, `issues assign`, `issues comment` |
| `releases:read` | `releases list`, `sourcemaps list` |
| `releases:write` | `sourcemaps upload`, `deploys new` |

A token with only the `instance_admin` ability cannot use the REST API. `auth login` then exits 12.

## The results of `auth login`

- The server accepts the token: the CLI writes the URL and the token to the user config file with mode 600. Exit 0.
- The server rejects the token: the CLI stores nothing. Exit 11. `next` is the URL of the token page.
- The server is older than v0.7.0: the CLI stores nothing. Exit 33. On such a server, use `MOTHTRAP_URL` and `MOTHTRAP_TOKEN`.
- No token and no terminal, or `--no-input`: exit 15. `next` is the URL of the token page. Show it to the user.
- A person denies the device login: exit 11. The CLI stores nothing.
- The device code expires, or the server does not accept it: exit 15. `next` is the command that starts a new login.
- `--device` on a server older than v0.8.0: exit 33. `next` is the URL of the token page.
- `auth login` does not take `--token`.

The user config file holds one URL and one token. A login to another URL replaces both. `auth logout` removes the token of the active URL. If `MOTHTRAP_TOKEN` is set, the CLI continues to use that token after a logout.

`auth status` shows the settings of the next command. `data.source` tells where each setting came from: `flag`, `env`, `project_file` or `user_file`. `data.token.hint` is a masked hint. The CLI never shows the token.

## The settings files

`.mothtrap.json` is in the repo. Commit it. It holds the URL and the project, never a token:

```json
{"url": "https://errors.example.com", "project": "shop"}
```

The user config file is `~/.config/mothtrap/config.toml`, or `$XDG_CONFIG_HOME/mothtrap/config.toml`. On Windows it is `%APPDATA%\mothtrap\config.toml`. The token of this file goes only to the URL of this file.

If the URL comes only from `.mothtrap.json`, and it is not the URL of the last login, a token of the env, of `--token` or of the standard input does not go to it. The CLI exits 10 with the code `url_not_confirmed`. `mcp connect` has the same rule. Show the URL and the path of the file to the user. Set `MOTHTRAP_URL` only when the user says that the URL is correct.

A value of digits only is a project id. Another value is a slug, or the organization slug and the project slug with one slash, for example `acme/shop`. A slug is unique in one organization only. If a slug matches projects in two organizations, the CLI exits 2, and each project is one more item in `errors`. The `next` of each item is the command for that project. Ask the user which project to use, then give the value of that `next`.

## The checks of `doctor`

Each check has a `status`: `ok`, `warn`, `fail` or `skip`. A warning or a failure has a `fix`. A warning keeps exit 0. The first failure sets the exit code: 10 to 13 for the token, 30 to 33 for the server, and 1 for the other checks.

| Check | What it checks |
|---|---|
| `config_file` | The user config file is valid TOML, with mode 600. |
| `url` | The URL exists and is valid. |
| `reachable` | `GET /healthz` answers 200. |
| `token` | The server accepts the token. |
| `server_version` | The server is v0.7.0 or later. |
| `token_expiry` | The token does not expire in the next 7 days. |
| `abilities` | The token has the ability of each command. |
| `project` | The default project is set, and the token can see it. |
| `clock` | The clock differs from the server clock by 120 seconds or less. |
| `git` | The current folder is in a git repository. |
| `skills` | The agent skills of this version are installed. |

`mothtrap doctor` is not the `doctor` of the server. It has no `--fix` flag.

## The agent skills

`skills install` writes the skills of this binary to the agent folders. It writes nothing until a person or an agent runs it.

| `--agent` | Project folder | Home folder (`--global`) | Read by |
|---|---|---|---|
| `claude` | `.claude/skills` | `~/.claude/skills` | Claude Code, Cursor |
| `agents` | `.agents/skills` | `~/.agents/skills` | Codex, Cursor, Gemini CLI and other agents |
| `cursor` | `.cursor/skills` | `~/.cursor/skills` | Cursor |

- With no `--agent`, the command writes the `claude` and `agents` folders. `--agent all` writes the three folders.
- The project folder is the nearest folder with `.git`.
- Each skill file ends with a marker line with the version and a hash. `skills install` replaces a file with an intact marker of another version.
- If a person changed a file, or a file has no marker, `skills install` keeps it and exits 3. Add `--force` only when the user agrees.
- `skills uninstall` removes only the files with an intact marker.

```sh
mothtrap skills install --dry-run
mothtrap skills install --global --agent all
mothtrap skills status
mothtrap skills read mothtrap-triage
```

`skills read` prints a skill with no install. An agent can use it to read a skill of this version.

## The MCP clients

The instance serves an MCP server at `/mcp`. `mcp connect` prints the config of one client. It calls no server. With no URL, it exits 10. One connection opens all the projects of the user of the token.

| `--client` | `--write` changes |
|---|---|
| `claude` | Runs `claude mcp add --scope user`, so the server is in all folders. |
| `codex` | Sets `[mcp_servers.mothtrap]` in `~/.codex/config.toml`. |
| `cursor` | Sets `mcpServers.mothtrap` in `~/.cursor/mcp.json`. |
| `json` | Prints a generic `mcpServers` object. `--write` does not take it. |
| `all` | The lines of `claude`, `codex` and `cursor`. |

- No config holds the token. Each config holds only the name of a variable: `MOTHTRAP_TOKEN` for Claude Code, `MOTHTRAP_CODEX_TOKEN` for Codex and `MOTHTRAP_CURSOR_TOKEN` for Cursor. Set the variable in the env of the agent.
- If an item of `data.written` has a `note`, the current folder has its own Claude Code entry. Show the `note` and the `next` command to the user.
- Before a change to a file, the CLI copies the file to `<file>.bak.<unix seconds>`.
- A second run changes nothing.

```sh
mothtrap mcp connect --client codex
mothtrap mcp connect --client all --write
```

## Global flags

| Flag | Help |
|---|---|
| `--url URL` | The URL of the Mothtrap instance. Env: MOTHTRAP_URL. |
| `--token TOKEN` | The API token. Env: MOTHTRAP_TOKEN. Prefer the env, because other users can see a flag in the process list. |
| `--project ID\|SLUG` | The id, the slug, or org-slug/project-slug of the project. Env: MOTHTRAP_PROJECT. Without it, the CLI reads "project" in .mothtrap.json. |
| `--json` | Write one JSON envelope to stdout. This is the default when stdout is not a terminal. |
| `--no-input` | Never ask a question. The CLI also never asks when stdin is not a terminal or CI=true. |
| `--fields FIELDS` | Keep only these fields of each record, for example --fields id,title. |
| `--quiet` | Write no messages and no warnings to stderr. Errors still show. |
| `--verbose` | Write each request and answer status to stderr. The token never shows. |
<!-- mothtrap-cli-version: 0.2.1 sha256: f9ccd023a08b6224a61507d29c0ad31f383e2576ef6f2d78a91df3225fc19eea -->
