# Commands: `mothtrap auth`

The facts of mothtrap-cli 0.1.0. The generator wrote this file from the command registry. `mothtrap commands <name> --json` gives the same facts as JSON.

## mothtrap auth login

Check an API token with the server, then store the URL and the token in the user config file.

- Usage: `mothtrap auth login [OPTIONS]`
- API route: GET /api/v1/me (server v0.7.0), with any product ability. The token page is \<url>/settings/tokens.
- Token ability: none
- Changes data: yes
- Can stop so that a person acts (exit 15): yes
- Exit codes: `0`, `1`, `2`, `11`, `12`, `15`, `30`, `31`, `32`, `33`, `40`
- JSON `data`: `{url, config_file, user{id, name, email}, organizations[{id, name, slug, role}], token{id, name, abilities, expires_at, last_used_at}, server{version, protocol}}`

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--with-token` | none | off | Read the token from the standard input and store it, for example: echo "$TOKEN" \| mothtrap auth login --with-token. |

Examples:

```sh
echo "$MOTHTRAP_TOKEN" | mothtrap auth login --url https://errors.example.com --with-token
mothtrap auth login --url https://errors.example.com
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
<!-- mothtrap-cli-version: 0.1.0 sha256: 0b2f5702d4b1607c0ee0151914f6e2053fc9a89e1663ad293c7bcf28397afd71 -->
