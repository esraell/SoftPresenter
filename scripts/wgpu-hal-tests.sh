#!/usr/bin/env bash
# Runs our own tests of the vendored wgpu-hal (third_party/wgpu-hal), on a Mac: the queue an Intel
# Mac's windows are shown through. The crate isn't in the workspace and has dev-dependencies the
# workspace doesn't, so cargo won't test it by its name from there: this makes a workspace of its
# own for it under target/, with the versions of our Cargo.lock.
# usage: scripts/wgpu-hal-tests.sh [cargo test's options, such as --target x86_64-apple-darwin]
set -euo pipefail
cd "$(dirname "$0")/.."
own=target/wgpu-hal-tests
mkdir -p "$own"
cp Cargo.lock rust-toolchain.toml "$own/"
rm -rf "$own/third_party"
cp -R third_party "$own/third_party"
cat > "$own/Cargo.toml" <<'END'
[workspace]
members = ["third_party/wgpu-hal"]
resolver = "2"

[patch.crates-io]
naga = { path = "third_party/naga" }
END
said=$(cd "$own" && cargo test --lib -p wgpu-hal --features metal "$@" shown_through 2>&1) || {
    echo "$said"
    exit 1
}
echo "$said" | grep '^test '
# A name changed would leave none to run, and that passes.
echo "$said" | grep -q '^test result: ok. [1-9]' || { echo "error: no test ran" >&2; exit 1; }
