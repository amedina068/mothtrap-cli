# Commands: `mothtrap skills`, `mothtrap mcp`

The facts of mothtrap-cli 0.2.1. The generator wrote this file from the command registry. `mothtrap commands <name> --json` gives the same facts as JSON.

## mothtrap skills list

List the agent skills that this binary embeds, with their versions and files.

- Usage: `mothtrap skills list [OPTIONS]`
- API route: none. The command runs on this computer only.
- Token ability: none
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `2`
- JSON `data`: `{version, items[{name, description, version, files[]}]}`

Examples:

```sh
mothtrap skills list
mothtrap skills list --json
```

## mothtrap skills read

Print one file of an embedded skill with no install, so an agent can read it.

- Usage: `mothtrap skills read [OPTIONS] <NAME> [FILE]`
- API route: none. The command runs on this computer only.
- Token ability: none
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `2`, `21`
- JSON `data`: `{name, file, content}`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `NAME` | text | yes | The name of the skill, for example mothtrap. |
| `FILE` | text | no | The file in the skill folder, for example references/issues.md. The default is SKILL.md. |

Examples:

```sh
mothtrap skills read mothtrap
mothtrap skills read mothtrap-triage references/issues.md
```

## mothtrap skills install

Write the skills to the agent folders of the project, or of the home folder with --global. The default agents are claude and agents.

- Usage: `mothtrap skills install [OPTIONS]`
- API route: none. The command runs on this computer only.
- Token ability: none
- Changes data: yes
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `2`, `3`, `40`
- JSON `data`: `{dry_run, written[{path}], skipped[{path, reason}], removed[{path}]}`

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--global` | none | off | Use the skill folders in the home folder, for example ~/.claude/skills. Without it, the CLI uses the project: the nearest folder with .git. |
| `--agent AGENT` | one of `claude`, `agents`, `cursor`, `all` | none | The agent folders, as a list: claude (.claude/skills), agents (.agents/skills, for Codex, Cursor, Gemini CLI and more), cursor (.cursor/skills) or all. |
| `--force` | none | off | Also replace the skill files that a person changed, and the files with no mothtrap-cli marker. |
| `--dry-run` | none | off | List the files that the command writes and removes. Write nothing. |

Examples:

```sh
mothtrap skills install
mothtrap skills install --global --agent all
mothtrap skills install --agent claude --dry-run
```

## mothtrap skills status

Compare the installed skills with this version in each agent folder of the project and of the home folder.

- Usage: `mothtrap skills status [OPTIONS]`
- API route: none. The command runs on this computer only.
- Token ability: none
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `2`, `40`
- JSON `data`: `{version, state, locations[{agent, scope, dir, state}], items[{path, skill, file, agent, scope, state}]}`

Examples:

```sh
mothtrap skills status
mothtrap skills status --json
```

## mothtrap skills uninstall

Remove the skill files that the CLI wrote. Files that a person changed stay. The default agents are all three.

- Usage: `mothtrap skills uninstall [OPTIONS]`
- API route: none. The command runs on this computer only.
- Token ability: none
- Changes data: yes
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `2`, `40`
- JSON `data`: `{items[{path, skill, file, agent, scope, state}]}`

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--global` | none | off | Use the skill folders in the home folder, for example ~/.claude/skills. Without it, the CLI uses the project: the nearest folder with .git. |
| `--agent AGENT` | one of `claude`, `agents`, `cursor`, `all` | none | The agent folders, as a list: claude (.claude/skills), agents (.agents/skills, for Codex, Cursor, Gemini CLI and more), cursor (.cursor/skills) or all. |

Examples:

```sh
mothtrap skills uninstall
mothtrap skills uninstall --global --agent claude
```

## mothtrap mcp connect

Print the MCP config of Claude Code, Codex or Cursor for the instance, or apply it with --write. One connection opens all your projects.

- Usage: `mothtrap mcp connect [OPTIONS]`
- API route: none. The command runs on this computer only.
- Token ability: none
- Changes data: yes
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `2`, `10`, `40`
- JSON `data`: `{client, lines[], written[{client, target, change, backup, note, next}]}`

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--client CLIENT` | one of `claude`, `codex`, `cursor`, `json`, `all` | `claude` | The MCP client: claude (Claude Code), codex, cursor, json (a generic mcpServers object) or all (claude, codex and cursor). |
| `--write` | none | off | Apply the config: run claude mcp add, or change ~/.codex/config.toml and ~/.cursor/mcp.json after a backup. Claude Code gets the server for all folders. The configs hold only the name of a variable, never the token. |

Examples:

```sh
mothtrap mcp connect --client claude
mothtrap mcp connect --client cursor --write
mothtrap mcp connect --client all --write
```
<!-- mothtrap-cli-version: 0.2.1 sha256: c99da2756afd5b78f518bc7a39f0712f3b2998054ea7c2484cb92e08b5919567 -->
