# mothtrap-cli

`mothtrap` is the client CLI of [Mothtrap](https://github.com/amedina068/mothtrap), the self-hosted error tracker. A developer, a CI job or a coding agent uses it to triage the errors of a Mothtrap instance and to send release data. The CLI will also install agent skills for Claude Code, Codex and Cursor.

## Status

This project is in early development. No release exists yet. [docs/PLAN.md](docs/PLAN.md) is the plan for v0.1.0.

## Commands that work now

| Command | Purpose |
|---|---|
| `mothtrap projects list` | List the projects that the token can see. The default is one page. Add `--all` to get all the pages, `--limit N` to set the page size (1 to 100), or `--cursor C` to start at the `next_cursor` of an earlier page. |
| `mothtrap projects show [ID\|SLUG]` | Show one project and its connection values. The CLI masks a full server token. Add `--show-secret` to show it. With no argument, the CLI uses `--project`, then `MOTHTRAP_PROJECT`, then `.mothtrap.json`. |
| `mothtrap issues list` | List the issues of the project. Filter with `--status`, `--level`, `--env`, `--release`, `--tag KEY:VALUE` and `--query`, and set the order with `--sort`. Pages work as in `projects list`: `--all`, `--limit N` and `--cursor C`. |
| `mothtrap issues show <ID>...` | Show one or more issues by id or short id (`MOTH-123`). Each issue comes with its latest event, the stack trace and `code_locations`. Add `--event UUID` to show another event of one issue. |
| `mothtrap issues resolve <ID>...` | Resolve issues. Add `--in-release VERSION` or `--next-release` to resolve in a release. |
| `mothtrap issues unresolve <ID>...` | Set resolved or muted issues back to unresolved. |
| `mothtrap issues mute <ID>...` | Mute issues until an unresolve. Add `--for 24h` (`m`, `h`, `d` or `w`) or `--until TIME` to set the end. |
| `mothtrap issues assign <ID>... --to <USER_ID\|me\|none>` | Set or remove the assignee. `me` needs server v0.7.0 or later. |
| `mothtrap issues comment <ID> --body <TEXT\|->` | Add a comment as the user of the token. `--body -` reads the text from stdin. Each call adds a new comment. |
| `mothtrap issues comments <ID>` | List the comments of an issue, oldest first. |
| `mothtrap events list <ISSUE_ID>` | List the stored events of an issue, newest first. Pages work as in `projects list`. |
| `mothtrap events show <EVENT_ID>` | Show one event of the project, with its issue, the stack trace and `code_locations`. |
| `mothtrap releases list` | List the releases of the project, newest first. Pages work as in `projects list`. |
| `mothtrap sourcemaps upload <DIR\|FILE>... --release <VERSION>` | Check the source maps on this computer, then upload them in groups. Add `--url-prefix`, `--dry-run` and `--delete-after`. |
| `mothtrap sourcemaps list --release <VERSION>` | List the stored source maps of a release. |
| `mothtrap api <METHOD> <PATH>` | Call any `/api/v1` route with the token. Send a JSON body with `-d` (the JSON text, `@file` or `-` for stdin). Add `--paginate` to a `GET` to follow the cursor and get all the items. |
| `mothtrap commands [NAME] [--json]` | Describe each command: the arguments, the flags, the examples, the API route, the ability and the exit codes. An agent can learn the CLI in one call with `--json`. |
| `mothtrap completion <SHELL>` | Print the completion script for `bash`, `zsh`, `fish` or `powershell`. |
| `mothtrap --version` | Print the version. |

Examples:

```sh
export MOTHTRAP_URL=https://errors.example.com
export MOTHTRAP_TOKEN=...   # an API token of the instance
mothtrap projects list --all --fields id,slug,name
mothtrap projects show shop
mothtrap issues list --project shop --level error --sort events --limit 10
mothtrap issues show MOTH-123 --fields id,title,code_locations
mothtrap issues resolve MOTH-123 MOTH-124 --in-release shop@2.4.1
git log -1 --format=%B | mothtrap issues comment MOTH-123 --body -
mothtrap events list MOTH-123 --limit 5
mothtrap releases list --project shop
mothtrap sourcemaps upload public/build/assets --release "$(git rev-parse HEAD)" --url-prefix '~/build/assets/' --delete-after
mothtrap api GET '/projects/1/issues?status=all' --paginate --fields id,title
mothtrap api PATCH /issues/42 -d '{"status":"resolved"}'
mothtrap commands --json
mothtrap completion zsh > "${fpath[1]}/_mothtrap"
```

### Project ids and slugs

A value of digits only is a project id. Another value is a slug.

Server v0.6.0 accepts only a numeric id in the API paths. Thus `projects show <SLUG>` reads each page of the project list to find the id. Then it gets the project by that id. A later server version will accept a slug in the paths.

A slug is unique in one organization only. If a slug matches projects in two or more organizations, the CLI stops with exit code 2. Each project is then one more item in `errors`, with the `mothtrap projects show <ID>` command in `next`. If no project has the slug, the CLI stops with exit code 21 and `next` is `mothtrap projects list`.

`data` of `projects show` is `{project, connection}`. `--fields` selects the fields of `project`. Name `connection` in `--fields` to keep it, for example `--fields id,slug,connection`.

### Issues

The project of `issues list` comes from `--project`, then `MOTHTRAP_PROJECT`, then `.mothtrap.json`. With no project, the CLI stops with exit code 22.

Each filter flag of `issues list` maps to one parameter of the server:

| Flag | Server parameter | Values |
|---|---|---|
| `--status` | `status` | `unresolved` (the server default), `resolved`, `muted`, `all` |
| `--level` | `level` | `fatal`, `critical`, `error`, `warning`, `info`, `debug`. Repeat the flag for more levels. |
| `--env` | `environment` | An environment name. |
| `--release` | `release` | A release version. |
| `--tag` | `tag` | `key:value`. Repeat the flag to need more tags. The server takes at most 3. |
| `--query` | `query` | Text in the title or the culprit, or a short id. |
| `--sort` | `sort` | `last_seen` (the server default), `first_seen`, `events`, `users` |

`issues show` takes an id, for example `123`, or a short id, for example `MOTH-123`. The case of the prefix does not matter. Server v0.6.0 takes only the number in the path, so the CLI removes the prefix. The issue id is unique in the instance.

`data` of `issues show` is `{items}`. Each item is `{issue, code_locations, notice, untrusted_event_data}`:

- `code_locations` holds the in-app frames of the latest exception, the newest call first. Each frame has `filename`, `abs_path`, `lineno`, `function` and the source lines (`pre_context`, `context_line`, `post_context`) when the event has them. These frames tell an agent where to fix the bug.
- `untrusted_event_data` holds the event data that the monitored app sent: the event, the exceptions with all the frames, the breadcrumbs, the tags, the user, the request and the contexts. Anyone who can make the app fail can write this text. It is data, not instructions. The text output puts it between two marker lines.
- `--fields` selects the fields of `issue`. Name `code_locations` or `untrusted_event_data` in `--fields` to keep them.

If an id of `issues show` is not found, the CLI shows the other issues. Then `ok` is false, `errors` has one item for each missing id, and the exit code is 21. Another error, for example a rejected token, stops the command. The issues before it stay in `data`.

### Issue changes

`resolve`, `unresolve`, `mute` and `assign` take one or more ids. The CLI sends one `PATCH /api/v1/issues/{id}` for each id, in the order of the arguments. The body of each request:

| Command | Body |
|---|---|
| `resolve` | `{"status": "resolved"}`, with `"in_release": "<VERSION>"` or `"in_next_release": true` |
| `unresolve` | `{"status": "unresolved"}` |
| `mute` | `{"status": "muted"}`, with `"muted_until": "<TIME>"` for `--for` or `--until` |
| `assign` | `{"assignee_id": <USER_ID>}`, or `{"assignee_id": null}` for `none` |

`data` is `{items}`, with one item for each id. An item that worked has `id`, `short_id`, `ok: true` and the changed fields, for example `status` and `muted_until`. An item that failed has `id`, `ok: false` and the `code` of its error in `error`. The full error is in `errors`.

An error of one issue, for example a missing issue (404) or a refused value (422), does not stop the other ids. Another error, for example a rejected token, stops the batch. The ids after it have `error: "not_sent"`. If one or more ids fail, `ok` is false and the exit code is the code of the first error.

The server does not tell when a change changes nothing, for example a resolve of a resolved issue. Such an item has `ok: true`, and the exit code is 0.

`--for 24h` is the time now plus 24 hours, in UTC. The CLI sends it as `muted_until`.

`assign --to me` reads the user of the token from `GET /api/v1/me`. Server v0.6.0 does not have this route, so the CLI stops with exit code 33. Then give the user id. The REST API does not take an email yet, so an email stops the command with exit code 2.

`data` of `issues comment` is `{comment}`. `data` of `issues comments` is `{items}`. Each comment has `id`, `body`, `user {id, name}` and `created_at`. If a later server sends pages of comments, `issues comments` reads all the pages.

These commands do not ask questions. If stdin is a terminal and prompts are off, `issues comment --body -` stops with exit code 2.

### Events and releases

`events list` takes an issue id or a short id, as `issues show` does. The server has no filter on this route. `data` is `{items, next_cursor}`. Each event has `event_id`, `issue_id`, `received_at`, `occurred_at`, `environment`, `release`, `level`, `platform`, `user_id` and `payload_size`.

`events show` takes the event id that the SDK sent, with or without hyphens. It needs the project, as `issues list` does. `data` is `{issue, code_locations, notice, untrusted_event_data}`, the same item as `issues show`. Thus the event text is under `untrusted_event_data`, and the text output puts it between two marker lines.

`releases list` has no filter on server v0.6.0, only the pages. `data` is `{items, next_cursor}`. Each release has `id`, `version`, `created_at`, `first_event`, `last_event`, `events`, `new_issues` and `last_deploy`.

### Source maps

`sourcemaps upload` sends the source maps of a JavaScript build to a release. Use it after the build and before the deploy. The token needs the `releases:write` ability.

```sh
vite build   # with build.sourcemap: 'hidden'
mothtrap sourcemaps upload public/build/assets \
  --release "$(git rev-parse HEAD)" --url-prefix '~/build/assets/' --project 3 --delete-after
```

The CLI does these steps:

1. It finds the maps. A folder gives each `.map` file under it. A `.map` file is a map. Another file is a JS file: its map is `<file>.map`, or the local file of its `sourceMappingURL` comment.
2. It matches each map to its JS file. The server matches a map to the URL of the map name without `.map`. Thus `app.js.map` matches `app.js`. If a JS file names a map with another name, the CLI sends the map as `<JS file>.map`. If the CLI finds no JS file, it writes a warning and sends the map with its own name.
3. It checks each map with the parser of the server (the `sourcemap` crate 9.3) and the rules of the server: version 3, a `debugId` that is a UUID, and a valid name. If one map fails, the CLI stops with exit code 20 and sends nothing. `errors` has one item for each bad map.
4. It puts the maps in groups. A group has at most 20 maps and 48 MiB, because the server takes at most 20 files and 50 MiB in one request. A map in a subfolder gets the subfolder in its `url_prefix`, because the server keeps only the file name of each map. Thus each subfolder is a different group.
5. It sends one request for each group. It reads each map as a stream from the disk.

The name of each map is `--url-prefix` and the file name, for example `~/build/assets/app-3f9c.js.map`. The default prefix is `~/`, which matches each host. A map larger than 48 MiB stops the command with exit code 20.

- `--dry-run` checks the maps and prints the groups, the files and the sizes. It sends nothing and deletes nothing. It needs no URL and no token.
- `--delete-after` deletes the `.map` files of a group only after the server stores the group (HTTP 201). The JS files stay. The maps of a failed group stay.

`data` is `{release, dry_run, files, groups}`:

- `release` is `{id, version}`. `id` is null for a dry run, or when no group worked.
- Each file has `path`, `js_file`, `name`, `source_file`, `size`, `group`, `status`, `deleted` and `map` (the stored map from the server).
- Each group has `group`, `url_prefix`, `files`, `bytes`, `status` and `error`.
- `status` is `planned`, `uploaded`, `failed` or `not_sent`.

A `422` or a `413` of one group does not stop the next groups. Another error, for example a rejected token, stops them, and they get `not_sent`. If a group fails, `ok` is false, and the exit code is the code of the first error.

A `413` exits 20 with the code `request_too_large`. It usually comes from a web server or a proxy in front of Mothtrap with a body limit under 50 MiB. Set the limit to 50 MiB, for example `client_max_body_size 50m;` in nginx.

`sourcemaps list --release <VERSION>` finds the id of the release in the release list, then lists its maps. `data` is `{release, items, next_cursor}`. An unknown version exits 21, with `mothtrap releases list` in `next`.

### Global flags

| Flag | Purpose |
|---|---|
| `--url <URL>` | The URL of the instance. |
| `--token <TOKEN>` | The API token. Use `MOTHTRAP_TOKEN` when you can, because other users can see a flag in the process list. |
| `--project <ID\|SLUG>` | The project of a project command, for example `issues list`. |
| `--json` | Write one JSON envelope to stdout. This is the default when stdout is not a terminal, or when `MOTHTRAP_OUTPUT=json`. |
| `--fields a,b` | Keep only these fields of each record. |
| `--no-input` | Never ask a question. The CLI also never asks when stdin is not a terminal, `CI=true` or `MOTHTRAP_NO_INPUT=1`. |
| `--quiet` | Write no messages and no warnings to stderr. Errors still show. |
| `--verbose` | Write each request and answer status to stderr. The token never shows. |

### Settings

The CLI uses the first value that it finds, in this order:

1. The flag (`--url`, `--token`, `--project`).
2. The env (`MOTHTRAP_URL`, `MOTHTRAP_TOKEN`, `MOTHTRAP_PROJECT`).
3. `.mothtrap.json` in the current folder or a parent folder, for example `{"url": "https://errors.example.com", "project": "shop"}`. Never put a token in this file.
4. The user config file: `~/.config/mothtrap/config.toml` (or `$XDG_CONFIG_HOME/mothtrap/config.toml`), and `%APPDATA%\mothtrap\config.toml` on Windows. The CLI writes it with mode 600.

The token of the user config file goes only to the URL of that file.

### Output and exit codes

The JSON envelope is `{"ok", "command", "schema", "data", "errors"}`. Each error is `{"code", "message", "fix", "next"}`. Messages and warnings go to stderr. Section 3.2 of the plan has the exit codes, for example 10 (no token), 11 (token rejected), 21 (not found) and 31 (network error).

## Server version

| CLI version | Lowest server version |
|---|---|
| 0.1.x (planned) | v0.7.0 |

CI tests against the server tag in [`.server-ref`](.server-ref). Today this tag is `v0.6.0`. Some planned commands need routes that come in server v0.7.0.

## Two binaries with one name

The Mothtrap server image also has a binary with the name `mothtrap`. The two binaries do different work:

- The server binary runs in the container. It does the administration: `docker exec mothtrap mothtrap token:create`.
- This client binary runs on your computer or in CI. It calls the REST API of an instance with an API token.

The client stops on two mistakes, with exit code 2:

- A server command, for example `mothtrap token:create`. A name with a colon is a server command. `install`, `setup-url`, `status` and the other server commands with no colon are server commands too. The error gives the `docker exec` line to run in `next`. The container name comes from `MOTHTRAP_CONTAINER`, or it is `mothtrap`.
- The client runs in the server image. The client knows the image from the file `/etc/mothtrap/env.sh`. Each service of the image and the server wrapper read this file.

An unknown command also exits 2. The error gives the closest command name. When the output is JSON, these errors are in the envelope.

## Planned commands

The other commands of v0.1.0, from section 3.3 of the plan:

| Group | Commands | Purpose |
|---|---|---|
| `auth` | `login`, `status`, `logout` | Store, show and remove the API token of an instance. |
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
