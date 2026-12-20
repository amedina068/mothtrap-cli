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
- `src/skills/`: the embedded skills (`include_dir!` of `skills/`), the marker, and the agent folders of `skills install`.
- `skills-src/<name>/body.md`: the hand-written part of each skill. A person edits these files.
- `skills-src/<name>/references/<file>.md`: the hand-written reference files of a skill. The generator copies them with the marker line.
- `skills/`: the generated skills. `cargo xtask skills` writes them. Do not edit them by hand. `npx skills add amedina068/mothtrap-cli` reads this folder.
- `xtask/`: `cargo xtask skills` (the generator), `cargo xtask skills --check` (the skill checks of CI) and `cargo xtask eval` (the skill eval).
- `evals/prompts.toml`: the prompts of the skill eval, with the expected skills and commands.
- `tests/`: the tests that run the real binary. `tests/e2e.rs` runs the binary against the real server image. `cargo test` skips it.
- `scripts/check-toolchains.sh`: makes sure that the toolchain versions agree.
- `.server-ref`: the server tag that CI tests against.
- `.server-digest`: the digest of the server image of `.server-ref`. The e2e tests pull the image by this digest.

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
9. Run `cargo xtask skills` to write the new command into the skill reference files. Commit `skills/`.
10. Add a row for the command to `COVERAGE` in `tests/e2e.rs`. Run the command in an e2e test, or give the reason for a skip. A test fails when a command has no row.

Do not write an `after_help` with examples in clap. The registry adds the examples of `META` to `--help`. A group command, for example `issues`, gets the first example of each command in the group.

A test fails when a clap command has no `META` entry, or when an entry has no clap command. List `exit_codes` in the order of the table, and include `Kind::Usage`.

## Skills

The skill text has two sources. A person writes `skills-src/<name>/body.md`. The command registry gives the tables and the reference files.

- A template line can hold `<!-- generated:exit-codes -->`, `<!-- generated:global-flags -->` or `<!-- generated:commands NAME [GROUP...] -->`. The last one also writes `references/NAME.md`.
- A hand-written reference file can hold `{{version}}` and the first two markers, but not a `commands` marker. Its name must not be the name of a generated reference file.
- Keep each `SKILL.md` under 200 lines. Put the core workflow and the safety rules in `SKILL.md`, and the details in reference files.
- After a change to a template, to a `META` entry or to a clap help text, run `cargo xtask skills`. Commit the changed `skills/` files.
- Each skill file ends with a marker line: `<!-- mothtrap-cli-version: <version> sha256: <hash> -->`. The hash covers the text before the marker. `skills install` replaces and `skills uninstall` removes only a file with an intact marker.
- A version bump changes each marker. Run `cargo xtask skills` in the version bump commit.

## Skill eval

`cargo xtask eval` checks that a model uses the skills correctly (section 4.4 of the plan). It sends each prompt of `evals/prompts.toml` with the three `SKILL.md` files to the Anthropic Messages API. The model names the skills that it loads and plans the commands. Code grades the answer:

- Trigger: the answer loads an expected skill. For a negative prompt, it loads no skill.
- Commands: each `mothtrap` command parses with the parser of `cargo xtask skills --check`. Each expected command matches a planned command.

The eval fails when fewer than 10 of 12 prompts pass, as a share of all the prompts. Today 14 of 16 must pass.

To run the eval on your computer:

```sh
ANTHROPIC_API_KEY=... cargo xtask eval
cargo xtask eval --model claude-sonnet-5-5
```

- The default model is `claude-haiku-5-5`. `--model` or `MOTHTRAP_EVAL_MODEL` selects another model.
- With no `ANTHROPIC_API_KEY`, the eval checks the prompt file, sends nothing and exits 0.
- Never print the key, and never write it into a file of the repo.
- CI runs the eval in `skill-eval.yml`: on a pull request with the label `skill-eval`, and each Monday. A pull request from a fork never runs it.
- After a change to a skill or to a command, add the label `skill-eval` to the pull request.
- To add a prompt, add a `[[prompt]]` table to `evals/prompts.toml`. A unit test checks that each expected command parses.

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
- If you change `.server-ref`, make a pull request for that change only. Change `.server-digest` in the same pull request. The section "Pin the server image" tells how.
- Write docs, comments of more than one line, commit messages and pull request text in Simple English (ASD-STE100, pragmatic mode).

## Checks

Run these checks before you push:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo xtask skills --check
scripts/check-toolchains.sh
```

If Docker runs on your computer, also run the e2e tests. They start the server image of `.server-ref` on a free port and remove it at the end:

```sh
cargo test --test e2e -- --ignored
```

Each e2e test starts its own server container, so the tests are independent. The containers and volumes have names that start with `mothtrap-cli-e2e-`. The tests use a free port on 127.0.0.1. They never touch a container or a volume with another name.

### Pin the server image

`.server-ref` is the tag for persons. `.server-digest` is the digest of the multi-platform image of that tag. To get the digest of a new tag, run:

```sh
docker buildx imagetools inspect ghcr.io/amedina068/mothtrap:0.7.0 --format '{{.Manifest.Digest}}'
```

Write the result, for example `sha256:6fe9...`, to `.server-digest`. A test makes sure that the file holds one SHA-256 digest.

If `cargo-deny` is installed, run `cargo deny --locked check licenses bans sources`. If `cargo-audit` is installed, run `cargo audit --deny warnings`. CI runs both.

## Commits

- Use Conventional Commits, for example `feat(issues): add issues list`.
- Do not merge your own pull request. The owner merges.
