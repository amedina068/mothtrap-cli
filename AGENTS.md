# mothtrap-cli

`mothtrap` is the client CLI of Mothtrap, the self-hosted error tracker. It calls the REST API of a Mothtrap instance. The server is in the repo `amedina068/mothtrap`.

## Read these files first

- [docs/PLAN.md](docs/PLAN.md) is the approved plan. Section 3 has the command tree, the JSON envelope and the exit codes. Section 6 has the slices.
- [README.md](README.md) describes the CLI for users.

Do not change a decision of the plan (D1 to D8) in a slice. If a slice needs a change, tell the owner first.

## Project layout

- `src/main.rs`: runs the guards, parses the arguments and returns an `ExitCode`.
- `src/lib.rs`: `execute` runs one command and writes its result.
- `src/cli.rs`: the clap tree and the global flags.
- `src/registry.rs`: the command metadata registry. `commands --json`, the examples of `--help` and the skill generator read it.
- `src/guard.rs`: the guards of decision D1 (a server command on the client, the client in the server image), and the clap errors in the envelope.
- `src/commands/`: one module for each command. A command returns a `Reply` or an `Error`.
- `src/output.rs`: the only module that writes to stdout and stderr. It has the JSON envelope, the TTY switch and `--fields`.
- `src/error.rs`: the one error type. Each `Kind` has one exit code of section 3.2 of the plan.
- `src/config.rs`: the URL, the token and the project from the flags, the env and the two config files.
- `src/client.rs`: the HTTP client: the token, the retry on `429` and the cursor pages.
- `tests/`: the tests that run the real binary. `tests/e2e.rs` runs the binary against the real server image. `cargo test` skips it.
- `scripts/check-toolchains.sh`: makes sure that the toolchain versions agree.
- `.server-ref`: the server tag that CI tests against.

## Add a command

The registry is the one source of truth for each command. Clap gives the name path, the summary, the usage, the arguments and the flags. The `META` entry gives the other facts.

1. Make a module in `src/commands/`, for example `src/commands/projects.rs`.
2. Put the clap `Args` struct in the module. Write the summary as the doc comment of the variant in `src/cli.rs`.
3. Put a `pub const META: Meta` in the same module, next to the `Args` struct.
4. In `META`, set `path`, two or more `examples`, `endpoint`, `ability`, `data`, `exit_codes`, `writes` and `needs_person`.
5. Add the variant to `Command` in `src/cli.rs`.
6. Add `&module::META` to `REGISTRY` in `src/registry.rs`.
7. Add the dispatch line to `execute` in `src/lib.rs`. Use `META.command()` as the envelope name.
8. Run `cargo test`. Then accept the new `commands --json` snapshot with `INSTA_UPDATE=always cargo test` and read the diff.

Do not write an `after_help` with examples in clap. The registry adds the examples of `META` to `--help`. A group command, for example `issues`, gets the first example of each command in the group.

A test fails when a clap command has no `META` entry, or when an entry has no clap command. List `exit_codes` in the order of the table, and include `Kind::Usage`.

## Rules

- One slice of the plan is one pull request to `main`.
- Write the failing test first. Then write the code.
- Write stdout only in `src/output.rs`. The `print_stdout` lint stops other modules.
- Write messages, progress and warnings to stderr.
- Return an `ExitCode` from `main`. Do not call `std::process::exit`.
- Do not use `unwrap` outside the tests. Give the error to the caller.
- Never print a token. Never write a token into a test fixture or a skill file.
- Keep the command names, the flags, the JSON envelope and the exit codes stable after a release. Agents and CI jobs depend on them.
- Add a dependency only when the slice needs it. `cargo machete` fails on an unused dependency.
- Pin each GitHub Action to a full commit SHA, with the version in a comment.
- If you change a toolchain version, change it in `rust-toolchain.toml`, `ci.yml`, `audit.yml` and `Cargo.toml` together.
- If you change `.server-ref`, make a pull request for that change only.
- Write docs, comments of more than one line, commit messages and pull request text in Simple English (ASD-STE100, pragmatic mode).

## Checks

Run these checks before you push:

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
scripts/check-toolchains.sh
```

If Docker runs on your computer, also run the e2e tests. They start the server image of `.server-ref` on a free port and remove it at the end:

```sh
cargo test --test e2e -- --ignored
```

If `cargo-deny` is installed, run `cargo deny --locked check licenses bans sources`. If `cargo-audit` is installed, run `cargo audit --deny warnings`. CI runs both.

## Commits

- Use Conventional Commits, for example `feat(issues): add issues list`.
- Do not merge your own pull request. The owner merges.
