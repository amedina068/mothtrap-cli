#!/usr/bin/env bash
# Checks that the Rust toolchain versions agree:
# - RUST_TOOLCHAIN in ci.yml, RUST_TOOLCHAIN in audit.yml and the channel of rust-toolchain.toml.
# - The major and minor version of MSRV_TOOLCHAIN in ci.yml and rust-version in Cargo.toml.
set -euo pipefail
cd "$(dirname "$0")/.."

value() {
    # The quoted value of a "KEY: "x"" line in a workflow file.
    sed -n "s/^ *$1: \"\(.*\)\"$/\1/p" "$2" | head -n 1
}

ci=$(value RUST_TOOLCHAIN .github/workflows/ci.yml)
audit=$(value RUST_TOOLCHAIN .github/workflows/audit.yml)
msrv=$(value MSRV_TOOLCHAIN .github/workflows/ci.yml)
toolchain=$(sed -n 's/^channel = "\(.*\)"$/\1/p' rust-toolchain.toml | head -n 1)
manifest=$(sed -n 's/^rust-version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)

failed=0
check() {
    if [ "$2" != "$3" ]; then
        echo "The toolchain versions do not agree: $1 ($2 and $3)." >&2
        failed=1
    fi
}

check "RUST_TOOLCHAIN in ci.yml and audit.yml" "$ci" "$audit"
check "RUST_TOOLCHAIN in ci.yml and the channel of rust-toolchain.toml" "$ci" "$toolchain"
check "MSRV_TOOLCHAIN in ci.yml and rust-version in Cargo.toml" "${msrv%.*}" "$manifest"

for name in ci audit msrv toolchain manifest; do
    if [ -z "${!name}" ]; then
        echo "The script cannot read the $name toolchain version." >&2
        failed=1
    fi
done

if [ "$failed" = 0 ]; then
    echo "The toolchain versions agree: $ci (checks), $msrv (MSRV), rust-version $manifest."
fi
exit "$failed"
