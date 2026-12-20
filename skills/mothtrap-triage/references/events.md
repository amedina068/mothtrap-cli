# Commands: `mothtrap events`

The facts of mothtrap-cli 0.1.0. The generator wrote this file from the command registry. `mothtrap commands <name> --json` gives the same facts as JSON.

## mothtrap events list

List the stored events of an issue, newest first.

- Usage: `mothtrap events list [OPTIONS] <ISSUE_ID>`
- API route: GET /api/v1/issues/{issue}/events. A server older than v0.8.0 gets the number of a short id.
- Token ability: `issues:read`
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `20`, `21`, `30`, `31`, `32`, `40`
- JSON `data`: `{items[{event_id, issue_id, received_at, occurred_at, environment, release, level, platform, user_id, payload_size}], next_cursor}`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `ISSUE_ID` | text | yes | The id or the short id of the issue, for example 123 or MOTH-123. |

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--all` | none | off | Get all the pages. Then next_cursor is null. |
| `--limit N` | text | none | The number of records in each page of the server, from 1 to 100. The server default is 25. |
| `--cursor CURSOR` | text | none | Start at this cursor: the next_cursor of an earlier page. |

Examples:

```sh
mothtrap events list MOTH-123
mothtrap events list 123 --limit 5 --fields event_id,received_at,release
mothtrap events list MOTH-123 --all
```

## mothtrap events show

Show one event of the project by its id, with its issue, the stack trace and the code locations.

- Usage: `mothtrap events show [OPTIONS] <EVENT_ID>`
- API route: GET /api/v1/projects/{project}/events/{event}. The CLI builds code_locations from the in-app frames.
- Token ability: `issues:read`
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `21`, `22`, `30`, `31`, `32`, `33`, `40`
- JSON `data`: `{issue{id, short_id, project_id, title, culprit, level, platform, status, is_regression, regressed_at, resolved_at, resolved_in_release, resolved_in_next_release, muted_until, first_seen, first_release, last_release, assignee{id, name}, last_seen, times_seen, users_seen}, code_locations[{filename, abs_path, lineno, colno, function, module, pre_context[], context_line, post_context[], source_url}], notice, untrusted_event_data{event, navigation, exceptions[{type, value, module, mechanism, frames[], raw_frames}], breadcrumbs[], tags[], user, request, contexts, laravel, tickets[], suspect_commits}}`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `EVENT_ID` | text | yes | The event id that the SDK sent: a UUID, with or without hyphens. |

Examples:

```sh
mothtrap events show 0f3c2a4e-8d1b-4c3a-9e5f-1a2b3c4d5e6f
mothtrap events show 0f3c2a4e8d1b4c3a9e5f1a2b3c4d5e6f --project shop --fields id,title,code_locations
```
<!-- mothtrap-cli-version: 0.1.0 sha256: d7bff7364c54cae082942a85c0123c999d9aedd1474392c9832a2c168f9fab24 -->
