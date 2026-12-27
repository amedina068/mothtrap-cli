# @mothtrap/cli

`mothtrap` is the client CLI of [Mothtrap](https://github.com/amedina068/mothtrap), the self-hosted error tracker. A developer, a CI job or a coding agent uses it to read and resolve the errors of a Mothtrap instance. It also sends source maps and deploys.

This npm package gives the native binary and the command `mothtrap`. It is not a JavaScript port.

## Install

```sh
npm install --global @mothtrap/cli
mothtrap --version
```

To run one command with no install:

```sh
npx @mothtrap/cli --version
```

## Upload the source maps of a build

Set `MOTHTRAP_URL`, `MOTHTRAP_TOKEN` and `MOTHTRAP_PROJECT`. Then run these commands:

```sh
npm run build
npx @mothtrap/cli sourcemaps upload --delete-after
```

The CLI finds the build folder, the release and the map names for Next.js, Vite, webpack and a plain `dist` folder.

## How the package works

- npm installs one platform package with the binary, for example `@mothtrap/cli-linux-x64`. The `os` and `cpu` fields select it.
- The packages have no install script. They work with `--ignore-scripts`, pnpm and Bun.
- The `mothtrap` command is a small Node launcher. It runs the binary of the platform package.
- Do not install with `--omit=optional`. The platform packages are optional dependencies.

The platforms are Linux x64 and arm64 (static binaries, glibc and musl), macOS x64 and arm64, and Windows x64.

The launcher adds the start time of Node to each call. If an agent or a CI job calls `mothtrap` many times, use the native install. The [install table](https://github.com/amedina068/mothtrap-cli#install) gives the other methods.

## Docs

The [README of the repo](https://github.com/amedina068/mothtrap-cli#readme) describes the commands, the JSON output, the exit codes and the agent skills.

- [CHANGELOG](https://github.com/amedina068/mothtrap-cli/blob/main/CHANGELOG.md)
- [Website](https://mothtrap.amedina.me)
- [Server](https://github.com/amedina068/mothtrap)
- [Protocol](https://github.com/amedina068/mothtrap-protocol)
- SDKs: [JavaScript](https://github.com/amedina068/mothtrap-js), [PHP](https://github.com/amedina068/mothtrap-php), [Laravel](https://github.com/amedina068/mothtrap-laravel), [Python](https://github.com/amedina068/mothtrap-python)

## License

MIT
