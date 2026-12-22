#!/usr/bin/env node
// The launcher of the npm package @mothtrap/cli. It gives the command
// `mothtrap`. It finds the native binary in the platform package of this
// computer, for example @mothtrap/cli-linux-x64, and runs it with the same
// arguments. The exit code of the binary is the exit code of the launcher.
//
// Install: npm install --global @mothtrap/cli
// One run with no install: npx @mothtrap/cli --version
//
// npm installs only the platform package that matches `os` and `cpu`. The
// packages have no install script.
"use strict";

const { spawnSync } = require("node:child_process");
const path = require("node:path");

const PLATFORMS = ["linux-x64", "linux-arm64", "darwin-x64", "darwin-arm64", "win32-x64"];
const INSTALL_URL = "https://github.com/amedina068/mothtrap-cli#install";

function fail(message) {
  process.stderr.write(`mothtrap: ${message}\n`);
  process.exit(1);
}

function binaryPath() {
  const platform = `${process.platform}-${process.arch}`;
  if (!PLATFORMS.includes(platform)) {
    fail(`the npm package has no binary for ${platform}. Read ${INSTALL_URL} for the other install methods.`);
  }
  const name = `@mothtrap/cli-${platform}`;
  const file = process.platform === "win32" ? "mothtrap.exe" : "mothtrap";
  try {
    return path.join(path.dirname(require.resolve(`${name}/package.json`)), "bin", file);
  } catch {
    fail(
      `the package ${name} is not installed. Install @mothtrap/cli again with the optional dependencies. ` +
        "Do not use --omit=optional or --no-optional.",
    );
  }
}

const result = spawnSync(binaryPath(), process.argv.slice(2), { stdio: "inherit" });
if (result.error) {
  fail(`cannot run the binary: ${result.error.message}`);
}
if (result.signal) {
  process.kill(process.pid, result.signal);
}
process.exitCode = result.status ?? 1;
