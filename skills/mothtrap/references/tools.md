# Commands: `mothtrap doctor`, `mothtrap api`, `mothtrap commands`, `mothtrap completion`

The facts of mothtrap-cli 0.1.0. The generator wrote this file from the command registry. `mothtrap commands <name> --json` gives the same facts as JSON.

## mothtrap doctor

Check the URL, the server, the token, the abilities, the project, the clock and the agent skills of this computer.

- Usage: `mothtrap doctor [OPTIONS]`
- API route: GET /healthz, GET /api/v1/me (server v0.7.0) and GET /api/v1/projects/{project}. On an older server, GET /api/v1/projects?per_page=1 checks the token.
- Token ability: none
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `13`, `30`, `31`, `32`, `33`
- JSON `data`: `{url, checks[{name, status, ok, message, fix}], summary{ok, warn, fail, skip}}`

Examples:

```sh
mothtrap doctor
mothtrap doctor --project shop
MOTHTRAP_URL=https://errors.example.com mothtrap doctor --json
```

## mothtrap api

Call any /api/v1 route with the token. The data is the answer body.

- Usage: `mothtrap api [OPTIONS] <METHOD> <PATH>`
- API route: any /api/v1 route
- Token ability: none
- Changes data: yes
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `3`, `10`, `11`, `12`, `13`, `20`, `21`, `30`, `31`, `32`, `40`
- JSON `data`: `the answer body of the server, or one list of all the items with --paginate`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `METHOD` | text | yes | The HTTP method: GET, POST, PUT, PATCH or DELETE. |
| `PATH` | text | yes | The path under /api/v1, for example /projects. It can have a query. |

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `-d, --data JSON\|@FILE\|-` | text | none | The JSON body: the JSON text, @FILE to read a file, or - to read stdin. |
| `--paginate` | none | off | Follow the cursor of each page and return all the items in one data list. GET only. |

Examples:

```sh
mothtrap api GET /projects
mothtrap api GET '/projects/1/issues?status=all' --paginate
mothtrap api PATCH /issues/42 -d '{"status":"resolved"}'
mothtrap api POST /issues/42/comments -d @comment.json
echo '{"body":"Fixed."}' | mothtrap api POST /issues/42/comments -d -
```

## mothtrap commands

Describe each command: the arguments, the flags, the examples, the API route, the ability and the exit codes.

- Usage: `mothtrap commands [OPTIONS] [NAME]...`
- API route: none. The command runs on this computer only.
- Token ability: none
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `2`
- JSON `data`: `{version, global_flags[], exit_codes[], commands[]}, or one command when NAME is given`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `NAME` | a list | no | Show only this command, for example api or issues list. |

Examples:

```sh
mothtrap commands
mothtrap commands --json
mothtrap commands api --json
```

## mothtrap completion

Print the shell completion script for bash, zsh, fish or PowerShell.

- Usage: `mothtrap completion [OPTIONS] <SHELL>`
- API route: none. The command runs on this computer only.
- Token ability: none
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `2`
- JSON `data`: `text only: the completion script, also when stdout is not a terminal`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `SHELL` | one of `bash`, `zsh`, `fish`, `powershell` | yes | The shell. |

Examples:

```sh
mothtrap completion bash > ~/.local/share/bash-completion/completions/mothtrap
mothtrap completion zsh > "${fpath[1]}/_mothtrap"
mothtrap completion fish > ~/.config/fish/completions/mothtrap.fish
mothtrap completion powershell >> $PROFILE
```
<!-- mothtrap-cli-version: 0.1.0 sha256: 12676ec5b4078cbb11fbc3c2b09447958954278309a7e3e68744c122c2e04789 -->
