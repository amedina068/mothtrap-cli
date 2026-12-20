# Commands: `mothtrap mcp`

The facts of mothtrap-cli 0.1.0. The generator wrote this file from the command registry. `mothtrap commands <name> --json` gives the same facts as JSON.

## mothtrap mcp connect

Print the MCP config of Claude Code, Codex or Cursor for the instance, or apply it with --write. The token stays in MOTHTRAP_TOKEN.

- Usage: `mothtrap mcp connect [OPTIONS]`
- API route: none. The command runs on this computer only.
- Token ability: none
- Changes data: yes
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `2`, `10`, `40`
- JSON `data`: `{client, lines[], written[{client, target, change, backup}]}`

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--client CLIENT` | one of `claude`, `codex`, `cursor`, `json`, `all` | `claude` | The MCP client: claude (Claude Code), codex, cursor, json (a generic mcpServers object) or all (claude, codex and cursor). |
| `--write` | none | off | Apply the config: run claude mcp add, or change ~/.codex/config.toml and ~/.cursor/mcp.json after a backup. The files hold only the name MOTHTRAP_TOKEN, never the token. |

Examples:

```sh
mothtrap mcp connect --client claude
mothtrap mcp connect --client cursor --write
mothtrap mcp connect --client all --write
```
<!-- mothtrap-cli-version: 0.1.0 sha256: 555b34a6640f902371eb14b1c069e0e88e6758d6f1214e1a1a82a34c230a3d39 -->
