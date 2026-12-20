# Commands: `mothtrap projects`

The facts of mothtrap-cli 0.1.0-beta.1. The generator wrote this file from the command registry. `mothtrap commands <name> --json` gives the same facts as JSON.

## mothtrap projects list

List the projects that the token can see, one page at a time or all of them.

- Usage: `mothtrap projects list [OPTIONS]`
- API route: GET /api/v1/projects
- Token ability: `projects:read`
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `20`, `30`, `31`, `32`, `40`
- JSON `data`: `{items[{id, organization_id, name, slug, platform, event_retention_days, rate_limit_per_minute, grouping_version, created_at}], next_cursor}`

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--all` | none | off | Get all the pages. Then next_cursor is null. |
| `--limit N` | text | none | The number of projects in each page of the server, from 1 to 100. The server default is 25. |
| `--cursor CURSOR` | text | none | Start at this cursor: the next_cursor of an earlier page. |

Examples:

```sh
mothtrap projects list
mothtrap projects list --all --fields id,slug,name
mothtrap projects list --limit 5
```

## mothtrap projects show

Show one project by id or slug, with its connection values and masked keys.

- Usage: `mothtrap projects show [OPTIONS] [ID|SLUG]`
- API route: GET /api/v1/projects/{project}. A slug first reads GET /api/v1/projects to find the id.
- Token ability: `projects:read`
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `21`, `22`, `30`, `31`, `32`, `40`
- JSON `data`: `{project{id, organization_id, name, slug, platform, event_retention_days, rate_limit_per_minute, grouping_version, created_at}, connection{id, name, slug, dsn, rollbar{endpoint, item_url, access_token, access_token_masked}, mothtrap{url, server_key, server_key_hint, browser_key, browser_key_allowed_origins}, rustybar}}`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `ID\|SLUG` | text | no | The id or the slug of the project. Digits only is an id. Without it, the CLI uses --project, then MOTHTRAP_PROJECT, then .mothtrap.json. |

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--show-secret` | none | off | Show a full server token of the connection. Without this flag, the CLI masks it. |

Examples:

```sh
mothtrap projects show 12
mothtrap projects show shop
mothtrap projects show --fields id,slug,connection
```
<!-- mothtrap-cli-version: 0.1.0-beta.1 sha256: 8cbfb1375490957aa46c21678fc0eea4ce8a3ca04e5dee0cb30fe650251bf659 -->
