# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# This file contains all code quality gates: compile checks, clippy
# linting, shellcheck, formatting and tests. The `fullcycle` recipe runs
# them all in sequence as a pre-push validation step.

# Run all tests (root workspace + gadget workspace + tools)
test: test-workspace test-gadgets test-tools

# Tools under `tools/` that the release depends on carry unittest
# suites in `tools/tests/`. They use only the Python standard library,
# so the CI runner's `python3` is enough.

# Run the tests of the tools under tools/
test-tools:
    PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s tools/tests -p 'test_*.py'

# `tools/flatten-emblem` needs skia-pathops and fonttools, so
# `test-tools` skips its tests; this runs the same suite with both,
# installed on the fly by uv.

# Run the tool tests including those that need skia-pathops and fonttools
test-tools-all:
    PYTHONDONTWRITEBYTECODE=1 uv run --quiet --with skia-pathops --with fonttools python -m unittest discover -s tools/tests -p 'test_*.py'

# `torchsnap-core`'s unit and integration tests run in `test-workspace`
# (`rewrite.just`). The integration tests under
# `crates/torchsnap-core/tests/` load the committed `.wasm` fixtures from
# `tests/fixtures/`, so run `just build-test-fixtures` first if you've
# edited any fixture source.

# The gadgets/ workspace defaults to wasm32-wasip2 via
# `.cargo/config.toml`, but `cargo test` must produce a host-native
# executable to actually run the tests. Detecting the host triple
# from `rustc -vV` keeps this portable across macOS/Linux/arm64/x64
# without hardcoding.

# Run gadget unit tests (forces host target over the wasm32-wasip2 default)
test-gadgets:
    cd gadgets && cargo test --target "$(rustc -vV | sed -n 's|host: ||p')"

# The coverage recipe runs the same suite as `test-workspace` with
# instrumentation and writes its report to the gitignored
# `target/coverage/`: an HTML report to browse and an `lcov.info` for
# tools that check single lines. It stays out of `fullcycle`, and needs
# cargo-llvm-cov and the `llvm-tools` rustup component (`just doctor`
# checks both). `coverage-crates` covers the root workspace (core,
# platform, ui, app and the release tool). The gadget workspace has no
# coverage recipe.

# Write test coverage reports for the Rust crates
coverage: coverage-crates

# Write test coverage reports for the root workspace (core, platform, ui, app)
coverage-crates:
    cargo llvm-cov --workspace --no-report
    cargo llvm-cov report --summary-only
    cargo llvm-cov report --html --output-dir target/coverage/crates
    cargo llvm-cov report --lcov --output-path target/coverage/crates/lcov.info

# Check compilation (Rust + WIT + WASM gadgets)
check: check-workspace check-wit check-gadgets

# Lint everything (Rust + WASM gadgets + shell scripts)
lint: lint-workspace lint-gadgets lint-shell

# Both clippy recipes deny warnings. Every crate in the repo lints
# clean, so anything new is a regression rather than noise added to a
# backlog; deliberately kept items carry a targeted `#[allow(...)]`.

# The gadgets/ workspace defaults to wasm32-wasip2 via
# `.cargo/config.toml`. Clippy runs on the host triple instead — the
# same compilation mode `test-gadgets` uses — so `--all-targets` also
# lints the `#[cfg(test)]` code, which only ever builds host-native.
# Detecting the host triple from `rustc -vV` keeps this portable
# across macOS/Linux/arm64/x64 without hardcoding.

# Lint gadget crates (forces host target over the wasm32-wasip2 default)
lint-gadgets:
    cd gadgets && cargo clippy --workspace --all-targets --target "$(rustc -vV | sed -n 's|host: ||p')" -- -D warnings

# `tools/lint-shell` finds the shell scripts by extension and shebang
# among the files git tracks or would track, so a new script needs no
# entry anywhere. Shell recipes in `Justfile` and `just/*.just` are not
# files of their own, and shellcheck does not see them.

# Lint shell scripts (shellcheck)
lint-shell:
    tools/lint-shell

# Format everything (Rust + WASM gadgets + WIT)
fmt: fmt-workspace fmt-gadgets fmt-wit

# Format gadget crates (cargo fmt)
fmt-gadgets:
    cargo fmt --manifest-path gadgets/Cargo.toml --all

# Check formatting without writing (Rust + WASM gadgets + WIT)
fmt-check: fmt-check-workspace fmt-check-gadgets fmt-check-wit

# Check gadget crate formatting
fmt-check-gadgets:
    cargo fmt --manifest-path gadgets/Cargo.toml --all --check

# The audit recipe queries the advisory database over the network, so
# it stays out of `fullcycle`. It checks every lockfile before failing,
# so one advisory does not hide the others.

# Check Rust dependencies against published security advisories
audit: audit-crates

# The root workspace's lockfile and the gadget workspace lockfile cover
# the code that ships. The fixture crates under
# `crates/torchsnap-core/tests/fixtures/` only produce test inputs and
# are not audited.

# Check the root and gadget Cargo lockfiles against the RustSec database
audit-crates:
    #!/usr/bin/env bash
    set -uo pipefail
    status=0
    for lockfile in Cargo.lock gadgets/Cargo.lock; do
        echo "== $lockfile"
        cargo audit --file "$lockfile" || status=1
    done
    exit "$status"

# The last step is `bundle-smoke` (`bundle.just`): it assembles a debug
# bundle and checks it, so a broken assembly shows on every push and not
# at release time. Signing, notarization and the DMG stay out of it.

# Run the full quality cycle: format check, lint, compile check, test, bundle smoke test
fullcycle:
    just fmt-check
    just lint
    just check
    just test
    just bundle-smoke
