# Commands: `mothtrap auth`, `mothtrap doctor`

The facts of mothtrap-cli 0.2.1. The generator wrote this file from the command registry. `mothtrap commands <name> --json` gives the same facts as JSON.

## mothtrap auth login

Log in with the browser (device login) or an API token, then store the URL and the token in the user config file.

- Usage: `mothtrap auth login [OPTIONS]`
- API route: GET /api/v1/me (server v0.7.0), with any product ability. The device login (server v0.8.0) sends POST /api/v1/auth/device and POST /api/v1/auth/token with no token. The token page is \<url>/settings/tokens.
- Token ability: none
- Changes data: yes
- Can stop so that a person acts (exit 15): yes
- Exit codes: `0`, `1`, `2`, `11`, `12`, `15`, `30`, `31`, `32`, `33`, `40`
- JSON `data`: `{url, config_file, user{id, name, email}, organizations[{id, name, slug, role}], token{id, name, abilities, expires_at, last_used_at}, server{version, protocol}}`

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--with-token` | none | off | Read the token from the standard input and store it, for example: echo "$TOKEN" \| mothtrap auth login --with-token. |
| `--device` | none | off | Use the device login, also with no terminal: approve the login in a browser. It needs server v0.8.0 or later. |
| `--no-browser` | none | off | Do not open a browser for the device login. The CLI shows the page and the code on stderr. |
| `--name NAME` | text | none | The name of the token of the device login. The default is "mothtrap-cli on \<host name>". |
| `--abilities ABILITY,...` | a list | none | The abilities of the token of the device login, comma-separated. The default is each product ability but issues:delete. |

Examples:

```sh
mothtrap auth login --url https://errors.example.com
echo "$MOTHTRAP_TOKEN" | mothtrap auth login --url https://errors.example.com --with-token
mothtrap auth login --url https://errors.example.com --device --no-browser
mothtrap auth login --with-token < token.txt
```

## mothtrap auth status

Show the URL, the masked token, the project, the source of each setting, and the user of the token.

- Usage: `mothtrap auth status [OPTIONS]`
- API route: GET /api/v1/me (server v0.7.0), with any product ability.
- Token ability: none
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `30`, `31`, `32`, `33`, `40`
- JSON `data`: `{url, project, source{url, token, project}, user{id, name, email}, organizations[{id, name, slug, role}], token{hint, id, name, abilities, expires_at, last_used_at}, server{version, protocol}}`

Examples:

```sh
mothtrap auth status
mothtrap auth status --fields url,source,token
MOTHTRAP_URL=https://errors.example.com mothtrap auth status --json
```

## mothtrap auth logout

Remove the stored token of the URL from the user config file.

- Usage: `mothtrap auth logout [OPTIONS]`
- API route: none. The command runs on this computer only.
- Token ability: none
- Changes data: yes
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `2`, `40`
- JSON `data`: `{url, removed}`

Examples:

```sh
mothtrap auth logout
mothtrap auth logout --url https://errors.example.com
```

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
<!-- mothtrap-cli-version: 0.2.1 sha256: 3332804f0fd105697b7c105050f705a9b877d941c7ccd1f32b3748f8834a655b -->
