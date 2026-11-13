#!/usr/bin/env bash
set -euo pipefail

# CI (.github/workflows/ci.yml) installs `dtolnay/rust-toolchain@stable`, which always
# resolves to whatever is newest-at-runtime -- not a pinned version. A locally installed
# `stable` toolchain drifts behind that over time (rustup doesn't auto-update it), so a new
# clippy lint can start failing on CI while staying invisible here. Update first so this
# script tests against the same "current stable" CI does, not a stale local snapshot of it.
rustup update stable --no-self-update

# No RUSTFLAGS here: any flag change rehashes every dependency (gpui and ~770 crates), which
# used to force a separate 18 GB target dir. `-D warnings` after `--` only reaches this
# workspace's own crates, and --all-targets covers tests and benches.
cargo check --all-features --workspace
cargo test --lib
cargo test -p remote-proto -p relay
cargo clippy --all-features --workspace --all-targets -- -D warnings
cargo fmt --check

# CI installs cargo-audit fresh every run (ephemeral runner); a persistent dev machine
# doesn't need to reinstall it every time, just make sure it's present at all.
command -v cargo-audit >/dev/null || cargo install cargo-audit --quiet
cargo audit
