# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# This file contains all code quality gates: type checking, clippy
# linting, eslint, shellcheck, formatting, and build verification. The
# `fullcycle` recipe runs them all in sequence as a pre-push validation
# step.

# Run all tests (root workspace + src-tauri + gadget workspace + frontend + tools)
test: test-workspace test-crates test-gadgets test-frontend test-tools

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

# Run the Rust test suite of the Tauri host
test-crates:
    cargo test --manifest-path src-tauri/Cargo.toml --workspace

# The gadgets/ workspace defaults to wasm32-wasip2 via
# `.cargo/config.toml`, but `cargo test` must produce a host-native
# executable to actually run the tests. Detecting the host triple
# from `rustc -vV` keeps this portable across macOS/Linux/arm64/x64
# without hardcoding.

# Run gadget unit tests (forces host target over the wasm32-wasip2 default)
test-gadgets:
    cd gadgets && cargo test --target "$(rustc -vV | sed -n 's|host: ||p')"

# Run the frontend test suite (Vitest)
test-frontend:
    bun run test

# The coverage recipes run the same suites as `test-crates` and
# `test-frontend` with instrumentation and write their reports to the
# gitignored `target/coverage/`: an HTML report to browse and an
# `lcov.info` per suite for tools that check single lines. They stay
# out of `fullcycle`. The Rust recipes need cargo-llvm-cov and the
# `llvm-tools` rustup component (`just doctor` checks both).
# `coverage-crates` covers the root workspace (core, platform, ui, app
# and the release tool), `coverage-tauri` the Tauri host in `src-tauri/`
# until the removal package deletes it. The gadget workspace has no
# coverage recipe.

# Write test coverage reports for the Rust crates and the frontend
coverage: coverage-crates coverage-tauri coverage-frontend

# Write test coverage reports for the root workspace (core, platform, ui, app)
coverage-crates:
    cargo llvm-cov --workspace --no-report
    cargo llvm-cov report --summary-only
    cargo llvm-cov report --html --output-dir target/coverage/crates
    cargo llvm-cov report --lcov --output-path target/coverage/crates/lcov.info

# Write test coverage reports for the src-tauri Rust crate
coverage-tauri:
    cargo llvm-cov --manifest-path src-tauri/Cargo.toml --workspace --no-report
    cargo llvm-cov report --manifest-path src-tauri/Cargo.toml --summary-only
    cargo llvm-cov report --manifest-path src-tauri/Cargo.toml --html --output-dir target/coverage/tauri
    cargo llvm-cov report --manifest-path src-tauri/Cargo.toml --lcov --output-path target/coverage/tauri/lcov.info

# Write test coverage reports for the frontend
coverage-frontend:
    bun run test --coverage

# Check compilation (Rust + WIT + WASM gadgets) and types (TypeScript)
check: check-workspace check-crates check-wit check-gadgets check-types

# Check the Tauri host compiles
check-crates:
    cargo check --manifest-path src-tauri/Cargo.toml --workspace

# Type-check the frontend
check-types:
    bun run tsc --noEmit

# Lint everything (Rust + WASM gadgets + frontend + shell scripts)
lint: lint-workspace lint-crates lint-gadgets lint-frontend lint-shell

# Both clippy recipes deny warnings. Every crate in the repo lints
# clean, so anything new is a regression rather than noise added to a
# backlog; deliberately kept items carry a targeted `#[allow(...)]`.

# Lint the Tauri host (clippy, including test and bench targets)
lint-crates:
    cargo clippy --manifest-path src-tauri/Cargo.toml --workspace --all-targets -- -D warnings

# The gadgets/ workspace defaults to wasm32-wasip2 via
# `.cargo/config.toml`. Clippy runs on the host triple instead — the
# same compilation mode `test-gadgets` uses — so `--all-targets` also
# lints the `#[cfg(test)]` code, which only ever builds host-native.
# Detecting the host triple from `rustc -vV` keeps this portable
# across macOS/Linux/arm64/x64 without hardcoding.

# Lint gadget crates (forces host target over the wasm32-wasip2 default)
lint-gadgets:
    cd gadgets && cargo clippy --workspace --all-targets --target "$(rustc -vV | sed -n 's|host: ||p')" -- -D warnings

# Lint frontend (eslint)
lint-frontend:
    bun run lint

# `tools/lint-shell` finds the shell scripts by extension and shebang
# among the files git tracks or would track, so a new script needs no
# entry anywhere. Shell recipes in `Justfile` and `just/*.just` are not
# files of their own, and shellcheck does not see them.

# Lint shell scripts (shellcheck)
lint-shell:
    tools/lint-shell

# Format everything (Rust + WASM gadgets + WIT + frontend)
fmt: fmt-workspace fmt-crates fmt-gadgets fmt-wit fmt-frontend

# Format the Tauri host (cargo fmt)
fmt-crates:
    cargo fmt --manifest-path src-tauri/Cargo.toml --all

# Format gadget crates (cargo fmt)
fmt-gadgets:
    cargo fmt --manifest-path gadgets/Cargo.toml --all

# Format frontend (prettier)
fmt-frontend:
    bun run fmt

# Check formatting without writing (Rust + WASM gadgets + WIT + frontend)
fmt-check: fmt-check-workspace fmt-check-crates fmt-check-gadgets fmt-check-wit fmt-check-frontend

# Check the Tauri host's formatting
fmt-check-crates:
    cargo fmt --manifest-path src-tauri/Cargo.toml --all --check

# Check gadget crate formatting
fmt-check-gadgets:
    cargo fmt --manifest-path gadgets/Cargo.toml --all --check

# Check frontend formatting
fmt-check-frontend:
    bun run fmt:check

# The audit recipes query the advisory databases over the network,
# so they stay out of `fullcycle`. Both check every lockfile before
# failing, so one advisory does not hide the others.

# Check Rust and JS dependencies against published security advisories
audit:
    #!/usr/bin/env bash
    set -uo pipefail
    status=0
    just audit-crates || status=1
    just audit-packages || status=1
    exit "$status"

# The root workspace's lockfile, the Tauri host's lockfile and the
# gadget workspace lockfile cover the code that ships. The fixture crates under `crates/torchsnap-core/tests/fixtures/`
# only produce test inputs and are not audited.

# Check the root, host and gadget Cargo lockfiles against the RustSec database
audit-crates:
    #!/usr/bin/env bash
    set -uo pipefail
    status=0
    for lockfile in Cargo.lock src-tauri/Cargo.lock gadgets/Cargo.lock; do
        echo "== $lockfile"
        cargo audit --file "$lockfile" || status=1
    done
    exit "$status"

# Check the host and every gadget frontend against the npm advisory database
audit-packages:
    #!/usr/bin/env bash
    set -uo pipefail
    status=0
    for project in . gadgets/*/frontend; do
        [ -f "$project/package.json" ] || continue
        echo "== $project"
        bun audit --cwd "$project" || status=1
    done
    exit "$status"

# Run the full quality cycle: format check, lint, type check, test, then build
fullcycle:
    just fmt-check
    just lint
    just check
    just test
    just build-frontend
