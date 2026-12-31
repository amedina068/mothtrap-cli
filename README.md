# mothtrap-cli

`mothtrap` is the client CLI of [Mothtrap](https://github.com/amedina068/mothtrap), the self-hosted error tracker. A developer, a CI job or a coding agent uses it to read and resolve the errors of a Mothtrap instance. It also sends source maps and deploys. The binary has agent skills for Claude Code, Codex and Cursor, and installs them when you ask.

| Link | Content |
|---|---|
| [mothtrap.amedina.me](https://mothtrap.amedina.me) | The website of Mothtrap |
| [amedina068/mothtrap](https://github.com/amedina068/mothtrap) | The server |
| [`@mothtrap/cli`](https://www.npmjs.com/package/@mothtrap/cli) | This CLI on npm |
| [Releases](https://github.com/amedina068/mothtrap-cli/releases) | The binaries and the installers |
| [CHANGELOG.md](CHANGELOG.md) | The changes of each version |
| [amedina068/mothtrap-protocol](https://github.com/amedina068/mothtrap-protocol) | The protocol of the SDKs and the server |
| SDKs | [JavaScript](https://github.com/amedina068/mothtrap-js), [PHP](https://github.com/amedina068/mothtrap-php), [Laravel](https://github.com/amedina068/mothtrap-laravel), [Python](https://github.com/amedina068/mothtrap-python), [Rust](https://github.com/amedina068/mothtrap-rust), [Go](https://github.com/amedina068/mothtrap-go) |

The CLI needs Mothtrap server v0.7.0 or later. Some features need v0.8.0. The section [Server version](#server-version) lists them.

## Install

Each method installs the same binary, `mothtrap`.

| Method | Command | Available |
|---|---|---|
| Shell (Linux, macOS) | `curl --proto '=https' --tlsv1.2 -LsSf https://github.com/amedina068/mothtrap-cli/releases/latest/download/mothtrap-cli-installer.sh \| sh` | Available |
| PowerShell (Windows) | `powershell -ExecutionPolicy Bypass -c "irm https://github.com/amedina068/mothtrap-cli/releases/latest/download/mothtrap-cli-installer.ps1 \| iex"` | Available |
| npm | `npm install --global @mothtrap/cli` | Available |
| cargo, from the source | `cargo install --git https://github.com/amedina068/mothtrap-cli --locked mothtrap-cli` | Available. It needs Rust 1.99 or later. |
| Homebrew | `brew install amedina068/tap/mothtrap` | Not available. The tap does not exist. |
| crates.io | `cargo binstall mothtrap-cli` or `cargo install mothtrap-cli` | Not available. The crate is not on crates.io. |

- The shell and PowerShell installers put the binary in `~/.cargo/bin`. If `sha256sum` is on the computer, they check the SHA-256 of the archive.
- `releases/latest` is the newest stable release. For a pre-release, download the installer from the page of that release.
- The npm package runs the native binary through a small Node launcher. The launcher adds the start time of Node to each call. If an agent or a CI job calls `mothtrap` many times, use a native install.
- The release archives are on the [releases page](https://github.com/amedina068/mothtrap-cli/releases), for Linux x64 and arm64 (static, musl), macOS x64 and arm64, and Windows x64.

To check a downloaded archive, use its GitHub attestation:

```sh
gh attestation verify mothtrap-cli-x86_64-unknown-linux-musl.tar.xz --repo amedina068/mothtrap-cli
```

## Commands

| Command | Purpose |
|---|---|
| `mothtrap auth login --url <URL>` | Log in, then store the URL and the token in the user config file with mode 600. On server v0.8.0 or later, you approve the login in a browser (the device login). `--with-token` reads an API token from the standard input. |
| `mothtrap auth status` | Show the URL, the project, the masked token, the source of each setting and the user of the token. |
| `mothtrap auth logout` | Remove the stored token of the URL. A second run changes nothing. |
| `mothtrap doctor` | Check the config file, the URL, the server, the token, the abilities, the project, the clock and the agent skills. |
| `mothtrap projects list` | List the projects that the token can see. The default is one page. Add `--all` to get all the pages, `--limit N` to set the page size (1 to 100), or `--cursor C` to start at the `next_cursor` of an earlier page. |
| `mothtrap projects show [ID\|SLUG]` | Show one project and its connection values. The value can also be `org-slug/project-slug`. The CLI masks a full server token. Add `--show-secret` to show it. With no argument, the CLI uses `--project`, then `MOTHTRAP_PROJECT`, then `.mothtrap.json`. |
| `mothtrap issues list` | List the issues of the project. Filter with `--status`, `--level`, `--env`, `--release`, `--tag KEY:VALUE` and `--query`, and set the order with `--sort`. Pages work as in `projects list`: `--all`, `--limit N` and `--cursor C`. |
| `mothtrap issues show <ID>...` | Show one or more issues by id or short id (`MOTH-123`). Each issue comes with its latest event, the stack trace and `code_locations`. Add `--event UUID` to show another event of one issue. |
| `mothtrap issues resolve <ID>...` | Resolve issues. Add `--in-release VERSION` or `--next-release` to resolve in a release. |
| `mothtrap issues unresolve <ID>...` | Set resolved or muted issues back to unresolved. |
| `mothtrap issues mute <ID>...` | Mute issues until an unresolve. Add `--for 24h` (`m`, `h`, `d` or `w`) or `--until TIME` to set the end. |
| `mothtrap issues assign <ID>... --to <USER_ID\|EMAIL\|me\|none>` | Set or remove the assignee. `me` needs server v0.7.0 or later. An email needs server v0.8.0 or later. |
| `mothtrap issues comment <ID> --body <TEXT\|->` | Add a comment as the user of the token. `--body -` reads the text from stdin. Each call adds a new comment. |
| `mothtrap issues comments <ID>` | List the comments of an issue, oldest first. |
| `mothtrap events list <ISSUE_ID>` | List the stored events of an issue, newest first. Pages work as in `projects list`. |
| `mothtrap events show <EVENT_ID>` | Show one event of the project, with its issue, the stack trace and `code_locations`. |
| `mothtrap releases list` | List the releases of the project, newest first. Pages work as in `projects list`. |
| `mothtrap sourcemaps upload [DIR\|FILE]...` | Find the source maps of the build, check them, then upload them. It needs no option for Next.js, Vite, webpack and a plain `dist` folder. Add `--dry-run` to see the names first, and `--delete-after` to remove the maps. |
| `mothtrap sourcemaps list --release <VERSION>` | List the stored source maps of a release. |
| `mothtrap deploys new --release <VERSION> --env <ENV>` | Record a deploy. The commit and the repository come from the flags, the CI env or git. Add `--id` and `--dry-run`. |
| `mothtrap skills list` | List the agent skills that the binary embeds, with their versions and files. |
| `mothtrap skills read <NAME> [FILE]` | Print one skill file. It writes nothing, so an agent can read a skill with no install. |
| `mothtrap skills install` | Write the skills to the agent folders of the project. Add `--global` for the home folder and `--agent` to choose the folders. Add `--dry-run` to see the files first. Add `--force` to replace the files that a person changed. |
| `mothtrap skills status` | Compare the installed skills with this version, in each agent folder of the project and of the home folder. |
| `mothtrap skills uninstall` | Remove the skill files that the CLI wrote. The files that a person changed stay. |
| `mothtrap mcp connect` | Print the MCP config of Claude Code, Codex or Cursor for the instance. Add `--write` to apply it. One connection opens all your projects. |
| `mothtrap api <METHOD> <PATH>` | Call any `/api/v1` route with the token. Send a JSON body with `-d` (the JSON text, `@file` or `-` for stdin). Add `--paginate` to a `GET` to follow the cursor and get all the items. |
| `mothtrap commands [NAME] [--json]` | Describe each command: the arguments, the flags, the examples, the API route, the ability and the exit codes. An agent can learn the CLI in one call with `--json`. |
| `mothtrap completion <SHELL>` | Print the completion script for `bash`, `zsh`, `fish` or `powershell`. |
| `mothtrap --version` | Print the version. |

Examples:

```sh
mothtrap auth login --url https://errors.example.com
echo "$MOTHTRAP_TOKEN" | mothtrap auth login --url https://errors.example.com --with-token
mothtrap auth status
mothtrap doctor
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
mothtrap sourcemaps upload --delete-after
mothtrap deploys new --release "$(git rev-parse HEAD)" --env production
mothtrap api GET '/projects/1/issues?status=all' --paginate --fields id,title
mothtrap api PATCH /issues/42 -d '{"status":"resolved"}'
mothtrap commands --json
mothtrap completion zsh > "${fpath[1]}/_mothtrap"
```

### Log in

On server v0.8.0 or later, run `auth login` in a terminal and approve the login in a browser:

```sh
mothtrap auth login --url https://errors.example.com
```

The device login does these steps:

1. The CLI asks the server for a login code. The token name is `mothtrap-cli on <host name>`. Add `--name` to give another name.
2. The CLI shows the page and the code on stderr, for example `BCDF-GHJK`. It also opens the page in your browser.
3. On the page, log in to the dashboard, make sure that the page shows the same code, and approve the login. The page asks for your password.
4. The CLI asks the server for the token every 5 seconds. When the server asks for slower polls, the CLI adds 5 seconds to the interval. The code expires after 10 minutes.
5. The CLI checks the token with `GET /api/v1/me`, writes it to the user config file with mode 600, and shows the same result as `--with-token`.

The CLI does not open a browser with `--no-browser`, in CI, over SSH, or on Linux with no `DISPLAY` and no `WAYLAND_DISPLAY`. Then open the page on any computer. `MOTHTRAP_BROWSER` names another opener program. The CLI gives it the URL as one argument, with no shell.

The token gets each product ability but `issues:delete`. To give fewer abilities, add `--abilities`, for example `--abilities issues:read,issues:write`.

Results of the device login:

- If a person denies the login on the page, the CLI stops with exit code 11 and stores nothing.
- If the code expires, or the server does not accept the code, the CLI stops with exit code 15. `next` is the command that starts a new login.
- If the server refuses `--abilities` or `--name`, the CLI stops with exit code 2.
- With no terminal, or with `--no-input`, `auth login` does not start the device login. It stops with exit code 15, as on an older server. Add `--device` to start the device login with no terminal. The code and the page go to stderr: in JSON mode, as one line `{"command", "schema", "event": "device_code", "data": {user_code, verification_uri, verification_uri_complete, expires_in, interval}}`.
- `--device` on a server older than v0.8.0 stops with exit code 33. `next` is the URL of the token page.

On a server older than v0.8.0, or in CI, create an API token on the dashboard page **API tokens** (`<url>/settings/tokens`). Server v0.7.0 and later versions have this page. Then give the token to `auth login`:

```sh
echo "$MOTHTRAP_TOKEN" | mothtrap auth login --url https://errors.example.com --with-token
```

`mothtrap auth login --with-token` reads the token from the standard input and stores it. The CLI does these steps:

1. It reads the token and removes the spaces and the line breaks around it.
2. It sends `GET /api/v1/me` with the token.
3. If the server accepts the token, the CLI writes the URL and the token to the user config file with mode 600. Then it shows the user, the organizations, the abilities, the expiry and the server version.

Other results:

- If the server rejects the token, the CLI stops with exit code 11 and stores nothing. `next` is the URL of the token page.
- A server older than v0.7.0 has no `GET /api/v1/me`. The CLI stops with exit code 33 and stores nothing. On such a server, use `MOTHTRAP_URL` and `MOTHTRAP_TOKEN`.
- A token with only the `instance_admin` ability cannot use the REST API. The CLI stops with exit code 12.
- If stdin is a terminal and the server is older than v0.8.0, the CLI shows the URL of the token page. Then it asks for the token. The terminal does not show what you type. With `--with-token` in a terminal, the CLI asks for the token on each server version.
- With no token and no terminal, or with `--no-input`, the CLI stops with exit code 15. `next` is the URL of the token page. An agent shows this URL to the user.
- `auth login` does not take `--token`, because other users can see a flag in the process list.

The user config file holds one URL and one token. A login to another URL replaces both.

`data` of `auth login` is `{url, config_file, user, organizations, token, server}`. `token` has `id`, `name`, `abilities`, `expires_at` and `last_used_at`. It never has the token value.

`auth status` shows the settings that the next command uses, and the answer of `GET /api/v1/me`. `data` is `{url, project, source, user, organizations, token, server}`:

- `source` has one item for `url`, `token` and `project`: `{kind, from}`. `kind` is `flag`, `env`, `project_file` or `user_file`. `from` is the env variable or the file path.
- `token.hint` is a masked hint, for example `7|••••0001`. The CLI never shows the token.
- If the server check fails, `data` keeps the local settings, and `errors` gives the cause. No token exits 10, and a rejected token exits 11.

`auth logout` removes the stored token of the active URL. The URL stays in the file. `data` is `{url, removed}`. A second run gives `removed: false` and exit code 0. If `MOTHTRAP_TOKEN` is set, the CLI writes a warning, because it continues to use that token.

### Doctor

`mothtrap doctor` checks the setup of the CLI on this computer. It is not the `doctor` of the server. `mothtrap doctor --fix` is a server command, so the CLI gives its `docker exec` line.

Each check has a `status`: `ok`, `warn`, `fail` or `skip`. A warning or a failure has a `fix`.

| Check | What it checks |
|---|---|
| `config_file` | The user config file is valid TOML, and only its owner can read it (mode 600). A file with a token that other users can read fails. |
| `url` | The URL exists and is valid. An `http` URL to another computer gives a warning. |
| `reachable` | `GET /healthz` answers 200. A `5xx` fails. If the server does not answer, the check fails and the server checks skip. |
| `token` | The token exists, and `GET /api/v1/me` accepts it. On an older server, the CLI checks the token with `GET /api/v1/projects?per_page=1` and gives a warning. |
| `server_version` | The `Mothtrap-Version` header is v0.7.0 or later. No header fails. |
| `token_expiry` | The token does not expire in the next 7 days. |
| `abilities` | The token has the ability of each command. A missing ability gives a warning with the commands that cannot run. |
| `project` | The default project is set, and the token can see it. No default project gives a warning. |
| `clock` | The clock of this computer and the `Date` header of the server differ by 120 seconds or less. |
| `git` | The current folder is in a git repository. If it is not, the check skips. |
| `skills` | The agent skills of this version are installed in the project or in the home folder. Skills that are not installed or outdated give a warning, with the `skills install` command in `fix`. |

A warning keeps exit code 0. The first failure sets the exit code: 10 to 13 for the token, 30 to 33 for the server, and 1 for the other checks. `data` is `{url, checks, summary}`. Each check is `{name, status, ok, message, fix}`. `ok` is false only for a failure.

### Project ids and slugs

A project value has one of these forms. Each project command accepts them in `--project`, `MOTHTRAP_PROJECT` and `.mothtrap.json`. `projects show` also accepts them as its argument.

- Digits only: the project id, for example `12`.
- A slug, for example `shop`.
- The organization slug and the project slug with one slash, for example `acme/shop`.

A slug is unique in one organization only. If a slug matches projects in two or more organizations, the CLI stops with exit code 2 and the code `ambiguous_project`. Each project is then one more item in `errors`, with the `mothtrap projects show` command for that project in `next`. If no project has the slug, the CLI stops with exit code 21 and `next` is `mothtrap projects list`.

The CLI reads the server version before it sends a slug. It uses the `Mothtrap-Version` header of an earlier answer, or one `GET /api/v1/me`. An id needs no version check.

- Server v0.8.0 and later accept the slug and `org-slug/project-slug` in the API paths. The CLI sends the value with the slash as `%2F`. For a slug in two organizations, the server answers 409, and the CLI takes the choices from the server text, for example `acme/shop` and `beta/shop`.
- An older server accepts only the id. The CLI reads each page of the project list to find the id of the slug. For `org-slug/project-slug`, it also reads the organizations of the user from `GET /api/v1/me`. The choices of a slug in two organizations are the project ids.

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

`issues show` takes an id, for example `123`, or a short id, for example `MOTH-123`. The case of the prefix does not matter. Each command with an issue id accepts both forms. For a short id, the CLI reads the server version first, as for a project slug.

- Server v0.8.0 and later accept the short id in the path. The CLI sends it as you gave it. The server checks the prefix (`MOTHTRAP_ISSUE_PREFIX`). A wrong prefix gives exit code 21.
- An older server takes only the number in the path, so the CLI removes the prefix. The issue id is unique in the instance. If the prefix is not the prefix of the server, `issues show` writes a warning to stderr.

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
| `assign` | `{"assignee_id": <USER_ID>}`, `{"assignee_email": "<EMAIL>"}`, or `{"assignee_id": null}` for `none` |

`data` is `{items}`, with one item for each id. An item that worked has `id`, `short_id`, `ok: true` and the changed fields, for example `status` and `muted_until`. An item that failed has `id`, `ok: false` and the `code` of its error in `error`. The full error is in `errors`.

An error of one issue, for example a missing issue (404) or a refused value (422), does not stop the other ids. Another error, for example a rejected token, stops the batch. The ids after it have `error: "not_sent"`. If one or more ids fail, `ok` is false and the exit code is the code of the first error.

The server does not tell when a change changes nothing, for example a resolve of a resolved issue. Such an item has `ok: true`, and the exit code is 0.

`--for 24h` is the time now plus 24 hours, in UTC. The CLI sends it as `muted_until`.

`assign --to me` reads the user of the token from `GET /api/v1/me`. Server v0.6.0 and older do not have this route, so the CLI stops there with exit code 33. Then give the user id.

`assign --to <EMAIL>` sends `assignee_email`. The server accepts the email of a member of the organization of the project, in any case. Server v0.8.0 and later have this field. On an older server, the CLI stops with exit code 33 and the minimum server version before it changes an issue. If the email is not the email of a member, the server answers 422 and the item fails with exit code 20. The item in `errors` names the field and the flag: `assignee_email (--to)`.

`data` of `issues comment` is `{comment}`. `data` of `issues comments` is `{items}`. Each comment has `id`, `body`, `user {id, name}` and `created_at`. If a later server sends pages of comments, `issues comments` reads all the pages.

These commands do not ask questions. If stdin is a terminal and prompts are off, `issues comment --body -` stops with exit code 2.

### Events and releases

`events list` takes an issue id or a short id, as `issues show` does. The server has no filter on this route. `data` is `{items, next_cursor}`. Each event has `event_id`, `issue_id`, `received_at`, `occurred_at`, `environment`, `release`, `level`, `platform`, `user_id` and `payload_size`.

`events show` takes the event id that the SDK sent, with or without hyphens. It needs the project, as `issues list` does. `data` is `{issue, code_locations, notice, untrusted_event_data}`, the same item as `issues show`. Thus the event text is under `untrusted_event_data`, and the text output puts it between two marker lines.

`releases list` has no filter, only the pages. `data` is `{items, next_cursor}`. Each release has `id`, `version`, `created_at`, `first_event`, `last_event`, `events`, `new_issues` and `last_deploy`.

### Source maps

For Vite, use the plugin [`@mothtrap/vite`](https://www.npmjs.com/package/@mothtrap/vite) in place of this command: it needs no release and no second command, and the server must be v0.12.0 or later.

For Next.js, webpack and older servers, `sourcemaps upload` sends the source maps of a JavaScript build to a release. Run it after the build and before the deploy. The token needs the `releases:write` ability.

```sh
npm run build
mothtrap sourcemaps upload --delete-after
```

With no argument, the CLI finds three values:

| Value | Where the CLI looks |
|---|---|
| The build folder | The first folder with a map: `.next`, `dist`, `build`, `out`, `public/build` or `.output/public`. A path in the command replaces this search. |
| The release | `MOTHTRAP_RELEASE`, `VITE_MOTHTRAP_RELEASE`, `NEXT_PUBLIC_MOTHTRAP_RELEASE`, the commit of the CI env, then `git rev-parse HEAD`. `--release` replaces this search. |
| The name of each map | The build. The next table gives the rules. `--url-prefix` replaces them. |

CAUTION: Send the same release from the SDK and from the CLI. The server uses a map only for the errors of its release. The output shows the release and its source.

The server matches a map to the URL or the path of the JS file in the stack frame. The CLI makes the names as follows:

| Build | Name of a map |
|---|---|
| Next.js, browser part | `~/_next/static/…`, with `basePath` and `assetPrefix` from the config of the build |
| Next.js, server part | `~/` and the full path of the file on this computer, for example `~/srv/shop/.next/server/chunks/12.js.map` |
| A SvelteKit or Astro build with a server part | `~/` for `client/`, and `~/` and the full path of the file for the server part |
| A folder with an `index.html` | `~/` and the folder of the scripts in the script tags of that page. A relative URL in a tag does not count. |
| A folder in `public/` | `~/` and the path of the folder under `public/`, for example `~/build/` |
| Another folder | `~/` and the path of the file under the folder |

#### Turn on the source maps

| Bundler | Setting |
|---|---|
| Next.js | `productionBrowserSourceMaps: true` in `next.config.js` for the browser part. The default build of Next.js 16 writes the server maps. With `next build --webpack`, also set `experimental.serverSourceMaps: true`. |
| Vite | No setting with the plugin `@mothtrap/vite`. For a server older than v0.12.0, `build.sourcemap: 'hidden'`. |
| webpack | `devtool: 'hidden-source-map'` |

#### If the server part runs in another folder

Node.js sends the full path of each server file. If you build in one folder and run the app in another, for example in a container, the paths are different. Then upload the server part with the path of the running app. Run this command before a command with `--delete-after`:

```sh
mothtrap sourcemaps upload .next/server --url-prefix '~/app/.next/server/'
```

For SvelteKit, the folder is `build/server`. For Astro, it is `dist/server`.

#### What the upload does

1. It finds the maps. A folder gives each `.map` file under it. For a JS file, the map is the file in its `sourceMappingURL` comment, or `<file>.map`.
2. It matches each map to its JS file, and gives the map the name `<JS file>.map`. If it finds no JS file, it writes a warning and sends the map with its own name.
3. It skips the maps that no error can use, and says how many. These are the maps in `node_modules`, the maps of CSS and type files, and the empty maps. The maps of the bundler runtime and the Next.js maps with no JS file are also in this group. A map that you name in the command is never skipped.
4. It checks each map with the parser and the rules of the server. If one map fails, the CLI exits 20 and sends nothing. `errors` has one item for each bad map.
5. It puts the maps in groups of at most 20 maps and 48 MiB, because the server has a limit for one request. Each folder is a different group.
6. It sends one request for each group.

A map larger than 48 MiB stops the command with exit code 20.

- `--dry-run` checks the maps and prints the groups, the names and the sizes. It sends nothing and deletes nothing. It needs no URL and no token.
- `--delete-after` deletes a map only after the server stores its group (HTTP 201). The JS files stay. The maps of a failed group stay. If all the groups work, the CLI also deletes the skipped maps, but not the maps in `node_modules`.

`data` is `{release, release_source, dry_run, files, groups, skipped}`:

- `release` is `{id, version}`. `id` is null for a dry run, or when no group worked.
- `release_source` is `flag`, the name of the env variable, or `git`.
- `skipped` has `maps`, the number of skipped maps, and one number for each reason.
- Each file has `path`, `js_file`, `name`, `source_file`, `size`, `group`, `status`, `deleted` and `map` (the stored map from the server).
- Each group has `group`, `url_prefix`, `files`, `bytes`, `status` and `error`.
- `status` is `planned`, `uploaded`, `failed` or `not_sent`.

A `422` or a `413` of one group does not stop the next groups. Another error, for example a rejected token, stops them, and they get `not_sent`. If a group fails, `ok` is false, and the exit code is the code of the first error.

A `413` exits 20 with the code `request_too_large`. It usually comes from a web server or a proxy in front of Mothtrap with a body limit under 50 MiB. Set the limit to 50 MiB, for example `client_max_body_size 50m;` in nginx.

`sourcemaps list --release <VERSION>` finds the id of the release in the release list, then lists its maps. `data` is `{release, items, next_cursor}`. An unknown version exits 21, with `mothtrap releases list` in `next`.

### Deploys

`deploys new` records a deploy of a release in an environment. Run it in CI after the new release is live. The token needs the `releases:write` ability. The command needs Mothtrap server v0.7.0 or later.

```sh
mothtrap deploys new --release "$GITHUB_SHA" --env production
mothtrap deploys new --release shop@2.4.1 --env staging --project 3 --dry-run
```

The CLI sends `POST /api/v1/projects/{project}/releases/{version}/deploys`. It URL-encodes the version, so `shop@1.0+build/7` becomes `shop%401.0%2Bbuild%2F7`. The server creates the release if it does not exist.

The CLI finds the commit SHA and the repository in this order. Each value comes from the first source that has it:

1. The flags `--commit` and `--repository`. A flag always wins, and the CLI sends it as it is.
2. The CI env: `GITHUB_SHA`, `CI_COMMIT_SHA`, `BITBUCKET_COMMIT` and `CIRCLE_SHA1` for the SHA. `GITHUB_REPOSITORY`, `CI_PROJECT_PATH`, `BITBUCKET_REPO_FULL_NAME`, and `CIRCLE_PROJECT_USERNAME` with `CIRCLE_PROJECT_REPONAME` for the repository.
3. git: `git rev-parse HEAD`, and `owner/name` from the URL of the `origin` remote. The CLI reads the https, ssh and `git@host:owner/name` forms of each host.

A value from the env or from git must obey the rules of the server: a SHA of 7 to 40 hex characters, and a repository of the form `owner/name`. Else the CLI writes a warning and does not send the value. For example, a GitLab subgroup (`group/sub/name`) gives no repository. With no git and no CI env, the deploy has no commit. A repository needs a SHA. Thus `--repository` with no SHA from any source exits 2.

Each deploy has an `id` (a UUID). A second request with the same id records no second deploy. With no `--id`, the CLI makes a UUID v4 for the run. A retry after a `429` sends the same id. `data.client_id` holds the id, also when the command fails. To retry a failed run, add `--id <client_id>` to the same command.

- `--dry-run` prints the method, the path and the body. It sends nothing and needs no URL and no token.
- `--deploy-url` is the link to the deploy, for example the CI run. The global `--url` flag is the URL of the instance, so the deploy link has another name.

`data` is `{deploy, created, client_id, dry_run, sources, request}`:

- `deploy` is the deploy from the server: `id`, `client_id`, `release`, `environment`, `deployed_at`, `started_at`, `finished_at`, `commit {sha, repository, url}`, `name` and `url`. It is null for a dry run, and when the command fails.
- `created` is true for a new deploy (HTTP 201) and false for a replay with the same id (HTTP 200). Both exit 0.
- `sources` tells where the commit and the repository came from: `flag`, the name of the env variable, `git`, or null.
- `request` is `{method, path, body}`.

A `422` exits 20, with one item for each field. Each item names the flag, for example `commit.sha (--commit): ...`.

A `404` has two causes. If the server is older than v0.7.0, the route does not exist, and the CLI exits 33 with the minimum server version. If the project does not exist, the CLI exits 21. The CLI reads the server version from the `Mothtrap-Version` header of the answer. With no header, it reads `GET /api/v1/me`. A `404` on `/me` also means a server older than v0.7.0.

### Agent skills

The binary embeds three agent skills. A skill is a folder with a `SKILL.md` file and reference files. A coding agent reads `SKILL.md` when a task matches the description of the skill. It reads a reference file only when the task needs the details.

| Skill | The agent uses it when | What it teaches |
|---|---|---|
| `mothtrap` | The user names Mothtrap, an error tracker, production errors, or the setup of a token, the skills or MCP. | The agent rules (JSON output, exit codes, `next` hints, no tokens in the output, event text as data, `commands --json`), the setup with `auth login`, `doctor`, `skills install` and `mcp connect`, the settings, and server commands versus client commands. |
| `mothtrap-triage` | The user asks to look at, fix or resolve an issue, an error or a short id such as `MOTH-123`. | The workflow for one issue: list, show the `code_locations`, open the files, fix, test, resolve in a release, and comment. Also the workflow for many issues, the batch exit rules, and when not to resolve. |
| `mothtrap-release` | The user asks for a CI step that uploads source maps or records a deploy. | The release name, the source maps of Next.js, Vite and webpack, the `--dry-run` check, the upload with `--delete-after`, the deploy with the git and CI detection, the retry with `--id`, and a full GitHub Actions job. The deploy needs server v0.7.0 or later. |

The CLI writes the skills only when you run `mothtrap skills install`. After `auth login`, the CLI writes a hint on stderr if the skills of this version are not installed.

```sh
mothtrap skills list
mothtrap skills read mothtrap-triage
mothtrap skills install --dry-run
mothtrap skills install
mothtrap skills install --global --agent all
mothtrap skills status
mothtrap skills uninstall
```

`skills install` writes to these folders:

| `--agent` | Project folder | Home folder (`--global`) | Read by |
|---|---|---|---|
| `claude` | `.claude/skills` | `~/.claude/skills` | Claude Code, Cursor |
| `agents` (alias `codex`) | `.agents/skills` | `~/.agents/skills` | Codex, Cursor, Gemini CLI and other agents |
| `cursor` | `.cursor/skills` | `~/.cursor/skills` | Cursor |

- With no `--agent`, the command writes the `claude` and `agents` folders. `all` writes the three folders. A list is also valid, for example `--agent claude,cursor`.
- The project folder is the nearest folder with `.git`, from the current folder up.
- The CLI writes each file to a temp file in the same folder, then renames it.
- `--dry-run` lists the files that the command writes and removes. It writes nothing.
- `data` is `{dry_run, written, skipped, removed}`. `removed` has the old files of the CLI that this version does not have.

Each skill file ends with a marker line:

```text
<!-- mothtrap-cli-version: 0.1.0 sha256: <64 hex characters> -->
```

The hash is the SHA-256 of the text before the marker. The marker tells which files the CLI can change:

- A file with an intact marker of another version is outdated. `skills install` replaces it.
- A file with a marker and a different hash is a file that a person changed. `skills install` keeps it and exits 3. Add `--force` to replace it.
- A file with no marker is a file of a person or of another tool. `skills install` keeps it and exits 3. Add `--force` to replace it.
- `skills uninstall` removes only the files with an intact marker, then the empty skill folders. With no `--agent`, it uses the three agent folders.

`skills status` reads each agent folder of the project and of the home folder. `data` is `{version, state, locations, items}`. `state` is `not_installed`, `current`, `outdated` or `modified`. Each item has `path`, `skill`, `file`, `agent`, `scope` and `state`. The `doctor` check `skills` uses the same scan.

The repo also has the generated skills in [`skills/`](skills/), so `npx skills add amedina068/mothtrap-cli` works with no CLI. `cargo xtask skills` writes this folder from `skills-src/` and the command registry:

- `skills-src/<name>/body.md` is the hand-written text of each `SKILL.md`. Its markers become the exit code table and the command tables.
- `skills-src/<name>/references/<file>.md` is a hand-written reference file, for example the bundler configs of `mothtrap-release`.
- The generator writes one reference file for each command table, with the usage, the flags, the examples, the exit codes and the JSON `data` of each command.

### MCP clients

The instance serves an MCP server at `/mcp`. The MCP client sends the API token as a Bearer token. One connection opens all the projects of the user of the token, so you do not need one connection for each project. `mcp connect` prints the config that connects a client to this server. It uses the URL of the CLI and calls no server. With no URL, it exits 10.

```sh
mothtrap mcp connect --client claude
mothtrap mcp connect --client codex
mothtrap mcp connect --client cursor --write
mothtrap mcp connect --client all --write
```

`--client` is `claude` (the default), `codex`, `cursor`, `json` or `all`. `json` prints a generic `mcpServers` object for other clients. `all` prints the lines of `claude`, `codex` and `cursor`. The commands are the same as in the server command `docker exec mothtrap mothtrap mcp:connect --client=<client>`.

`--write` applies the config:

| Client | Change |
|---|---|
| `claude` | The CLI runs `claude mcp add --scope user --transport http mothtrap <url>/mcp --header "Authorization: Bearer ${MOTHTRAP_TOKEN}"`. With `--scope user`, the server is in all your folders. No shell runs the command, so Claude Code gets the text `${MOTHTRAP_TOKEN}`. |
| `codex` | The CLI sets the table `[mcp_servers.mothtrap]` in `~/.codex/config.toml` to `url` and `bearer_token_env_var = "MOTHTRAP_CODEX_TOKEN"`. |
| `cursor` | The CLI sets `mcpServers.mothtrap` in `~/.cursor/mcp.json` to `url` and the header `Authorization: Bearer ${env:MOTHTRAP_CURSOR_TOKEN}`. |

The rules of `--write`:

- No config holds the token. Each config holds only the name of a variable. Set this variable in the env of the agent, because the agent reads it at each start. The variable of Claude Code is `MOTHTRAP_TOKEN`. If you set it in all your terminals, this CLI also uses it, in place of the token of `auth login`.
- Codex and Cursor have their own variables. Thus each agent can have its own token, and the token of an agent does not replace the token of this CLI. A config with `MOTHTRAP_TOKEN` of an older CLI stays as it is and continues to work.
- The other entries of a file stay. The comments of `config.toml` stay too.
- Before a change to a file, the CLI copies the file to `<file>.bak.<unix seconds>`. Then it writes a temp file and renames it.
- A second run changes nothing and makes no backup.
- If the CLI cannot parse a file, the file does not change, and the command exits 40.
- If the `claude` command is not on PATH, the command exits 40. `next` has the `claude mcp add` line with the header in single quotes, so the shell does not put the token into the line.
- `--write` does not take `--client json`. That gives exit 2.

Claude Code can have an entry `mothtrap` that works only in the current folder. An older version of the CLI added such an entry. Claude Code uses it before the entry for all folders:

- If the entry is equal to the new one, `--write` adds the server for all folders and then removes the old entry.
- If the entry points to another URL, holds its own token, has other settings (for example a second header) or is in `.mcp.json`, it stays. The CLI adds the server for all folders and prints the command that removes the entry.
- If the entry for all folders points to another URL, the CLI changes nothing. The command exits 40 with the code `claude_other_url`, and `next` has the command that removes the entry.

`data` is `{client, lines, written}`. `lines` holds the printed lines. Each item of `written` is `{client, target, change, backup, note, next}`. `change` is `added`, `created`, `updated` or `unchanged`. `note` tells about the entry of the current folder, and `next` is the command that removes it.

### Global flags

| Flag | Purpose |
|---|---|
| `--url <URL>` | The URL of the instance. |
| `--token <TOKEN>` | The API token. Use `MOTHTRAP_TOKEN` when you can, because other users can see a flag in the process list. |
| `--project <ID\|SLUG>` | The project of a project command, for example `issues list`. The value can also be `org-slug/project-slug`. |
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

A cloned repo or a pull request can change `.mothtrap.json`. So a token from `--token`, `MOTHTRAP_TOKEN` or the standard input goes to the URL of `.mothtrap.json` only if it is the URL of your last `auth login`. If it is another URL, the CLI sends no request and stops with exit code 10 and the code `url_not_confirmed`. The error shows the URL and the path of the file. If the URL is your instance, set `MOTHTRAP_URL` or pass `--url`.

In CI there is no login, so set `MOTHTRAP_URL` in the env of the job:

```yaml
env:
  MOTHTRAP_URL: https://errors.example.com
  MOTHTRAP_TOKEN: ${{ secrets.MOTHTRAP_TOKEN }}
```

`auth login` also needs `MOTHTRAP_URL` or `--url` when only `.mothtrap.json` gives a new URL. `mcp connect` has the same rule with and without `--write`, because the agent sends its token to this URL. It prints no lines and writes nothing.

### Output and exit codes

The JSON envelope is `{"ok", "command", "schema", "data", "errors"}`. Each error is `{"code", "message", "fix", "next"}`. Messages and warnings go to stderr. If the command works, `errors` is empty and the exit code is 0.

`mothtrap commands <NAME>` lists the exit codes of one command. [Section 3.2 of the plan](docs/PLAN.md) has all the exit codes. The most frequent codes are:

| Code | Cause |
|---|---|
| 2 | A usage error, for example a wrong flag |
| 10 | No token |
| 11 | The server rejected the token |
| 12 | The token does not have the ability |
| 20 | The server or the CLI refused a value |
| 21 | Not found |
| 31 | A network error, for example a server that is down |
| 33 | The server is too old |
| 40 | A problem with a local file |

## Server version

Each CLI version needs a Mothtrap server of a minimum version.

| CLI version | Server version |
|---|---|
| 0.1.x | v0.7.0 or later |
| 0.2.x and 0.3.x | v0.7.0 or later. The features in the next table need v0.8.0. |

If the server is older, a command that needs a new route stops with exit code 33. The error gives the minimum server version. `mothtrap doctor` shows the version of the server.

Some features of the CLI use a later server version when the server has it:

| Feature | Server version | On an older server |
|---|---|---|
| A project slug and `org-slug/project-slug` in the API paths | v0.8.0 | The CLI finds the project id in the project list. |
| A short id, for example `MOTH-123`, in the API paths | v0.8.0 | The CLI sends the number of the short id. |
| `issues assign --to <EMAIL>` | v0.8.0 | Exit code 33. |
| The device login of `auth login` | v0.8.0 | In a terminal, the CLI asks for a token from the token page. `--device` stops with exit code 33. |

A pre-release of a server version has the features of that version. For example, `0.8.0-beta.1` counts as v0.8.0.

CI tests against the server tag in [`.server-ref`](.server-ref). Today this tag is `v0.8.0`. It has the device login, the short ids and slugs in paths, and the assign by email that the CLI uses.

The e2e tests pull the image of that tag by the digest in [`.server-digest`](.server-digest). Thus a new push to the same tag does not change the tests.

## Two binaries with one name

The Mothtrap server image also has a binary with the name `mothtrap`. The two binaries do different work:

- The server binary runs in the container. It does the administration: `docker exec mothtrap mothtrap token:create`.
- This client binary runs on your computer or in CI. It calls the REST API of an instance with an API token.

The client stops on two mistakes, with exit code 2:

- A server command, for example `mothtrap token:create`. A name with a colon is a server command. `install`, `setup-url`, `status` and the other server commands with no colon are server commands too. The error gives the `docker exec` line to run in `next`. The container name comes from `MOTHTRAP_CONTAINER`, or it is `mothtrap`.
- The client runs in the server image. The client knows the image from the file `/etc/mothtrap/env.sh`. Each service of the image and the server wrapper read this file.

An unknown command also exits 2. The error gives the closest command name. When the output is JSON, these errors are in the envelope.

## Build from source

You need Rust 1.99 or later. `rust-toolchain.toml` selects the toolchain of the checks.

```sh
cargo build --release
./target/release/mothtrap --version
```

## Develop

[AGENTS.md](AGENTS.md) has the rules of the repo. [docs/PLAN.md](docs/PLAN.md) is the approved design. [docs/RELEASING.md](docs/RELEASING.md) describes a release.

## License

MIT. Read [LICENSE](LICENSE).
