# Changelog

This file lists the changes that a user of `mothtrap` can see. The newest version is first.

## Unreleased

### Security

- A token from `MOTHTRAP_TOKEN`, `--token` or the standard input goes to the URL of `.mothtrap.json` only if it is the URL of your last `auth login`. Before, a cloned repo or a pull request was able to change this file and get the token.
- **If your CI sets only `MOTHTRAP_TOKEN`, add one line to the env of the job:** `MOTHTRAP_URL: https://errors.example.com`, with the URL of your instance. Without this line, the CLI stops with exit code 10 and the code `url_not_confirmed`.
- `auth login` needs `--url` or `MOTHTRAP_URL` when only `.mothtrap.json` gives a new URL.
- `mcp connect --write` shows a warning with the URL and the path of `.mothtrap.json` before it writes a config for that URL.

## 0.2.1 - 2026-12-23

- The main npm package has the name [`@mothtrap/cli`](https://www.npmjs.com/package/@mothtrap/cli). The command is still `mothtrap`.
- `projects show` no longer shows the connection values of other error trackers. Mothtrap server v0.9.0 does not accept their SDKs.

## 0.2.0 - 2026-12-20

- `auth login` uses the device login on Mothtrap server v0.8.0 or later. You approve the login in a browser.
- `issues assign --to` accepts the email of a member. This needs server v0.8.0 or later.
- On server v0.8.0 or later, the CLI sends project slugs and short ids as you give them.

## 0.1.0 - 2026-12-19

- The first stable release. It has the commands for projects, issues, events, releases, source maps, deploys, agent skills and MCP.

## 0.1.0-beta.1 - 2026-12-19

- The first pre-release. It is a test of the release process.
