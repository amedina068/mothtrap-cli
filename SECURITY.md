# Security policy

Only the latest release gets security fixes. If you use an older version, update first.

## Report a security problem

Do not open a public issue, a discussion or a pull request for a security problem. A public report shows the problem to attackers before a fix exists.

1. Open the [private report form](https://github.com/amedina068/mothtrap/security/advisories/new) of the main Mothtrap repo. It is also for the SDKs, the CLI and the protocol.
2. Write `mothtrap-cli` in the title.
3. Put these items in the report:
   - The version of the CLI (`mothtrap --version`) and of the server.
   - The operating system and the install method.
   - The steps that show the problem.
   - The effect: what an attacker can read, change or send.
   - A fix, if you have one.

Do not put real events, real stack traces or real keys in the report. Use `example.com` and fake values.

## What happens next

One person maintains this project, so answers are not immediate. The maintainer replies in the advisory, prepares a fix in private and publishes a release. Then the advisory becomes public. It gives you credit, unless you ask to stay anonymous.

## How the CLI protects the token

- On Linux and macOS, the CLI writes the token to the user config file with mode 600.
- The CLI does not follow a redirect, because a redirect can send the token to another host.
- A token from `MOTHTRAP_TOKEN` goes to the URL of `.mothtrap.json` only if it is the URL of your last `auth login`. The [changelog](CHANGELOG.md) of version 0.3.0 has the rule.
- `auth status` and `projects show` mask the token and the server key. `projects show` needs `--show-secret` for the full key. `mothtrap api` prints the answer of the server with no mask.
