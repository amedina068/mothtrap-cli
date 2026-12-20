# Commands: `mothtrap releases`

The facts of mothtrap-cli 0.2.0. The generator wrote this file from the command registry. `mothtrap commands <name> --json` gives the same facts as JSON.

## mothtrap releases list

List the releases of the project, newest first, with their counts of events and new issues.

- Usage: `mothtrap releases list [OPTIONS]`
- API route: GET /api/v1/projects/{project}/releases. A server older than v0.8.0 gets the project id: the CLI finds a slug in GET /api/v1/projects.
- Token ability: `releases:read`
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `20`, `21`, `22`, `30`, `31`, `32`, `33`, `40`
- JSON `data`: `{items[{id, version, created_at, first_event, last_event, events, new_issues, last_deploy{environment, deployed_at}}], next_cursor}`

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--all` | none | off | Get all the pages. Then next_cursor is null. |
| `--limit N` | text | none | The number of records in each page of the server, from 1 to 100. The server default is 25. |
| `--cursor CURSOR` | text | none | Start at this cursor: the next_cursor of an earlier page. |

Examples:

```sh
mothtrap releases list
mothtrap releases list --project shop --limit 5 --fields version,events,new_issues
mothtrap releases list --all
```
<!-- mothtrap-cli-version: 0.2.0 sha256: 314a3810ae82b021ed8ef385101981930452f0fa7e3bafde30f4ae6a05459dac -->
