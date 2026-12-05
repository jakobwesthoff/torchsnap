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

# The unit and integration tests of the crates run in `test-workspace`
# (`workspace.just`). The tests of `torchsnap-gadget-runtime`, under its
# `src/` and `tests/`, load the committed `.wasm` fixtures from
# `crates/torchsnap-gadget-runtime/tests/fixtures/`, so run `just
# build-test-fixtures` first if you've edited any fixture source.

# The gadgets/ workspace defaults to wasm32-wasip2 via
# `.cargo/config.toml`, but `cargo test` must produce a host-native
# executable to actually run the tests. Detecting the host triple
# from `rustc -vV` keeps this portable across macOS/Linux/arm64/x64
# without hardcoding.

# Run gadget unit tests (forces host target over the wasm32-wasip2 default),
# and the model crate's once more as the host builds it, with `Send` tasks
test-gadgets:
    cd gadgets && cargo test --target "$(rustc -vV | sed -n 's|host: ||p')"
    cd gadgets && cargo test -p torchsnap-gadget-ui --features send-tasks --target "$(rustc -vV | sed -n 's|host: ||p')"

# `name` is a crate directory under `gadgets/`: a gadget's, as for
# `build-gadget`, or one of the SDK crates. Further arguments go to
# `cargo test` as they are: a test name to filter by, or
# `-- --nocapture`. With positional arguments, the script reads the
# arguments as `$1`, `$2`, ..., so a test name with a space stays whole.

# Run the tests of one gadget on the host target
[positional-arguments]
test-gadget name *args:
    #!/usr/bin/env bash
    set -euo pipefail
    name="$1"
    shift
    if [ ! -f "gadgets/$name/Cargo.toml" ]; then
        echo "no crate at gadgets/$name/" >&2
        exit 1
    fi
    cd gadgets
    cargo test --manifest-path "$name/Cargo.toml" --target "$(rustc -vV | sed -n 's|host: ||p')" "$@"

# The coverage recipe runs the same suite as `test-workspace` with
# instrumentation and writes its report to the gitignored
# `target/coverage/`: an HTML report to browse and an `lcov.info` for
# tools that check single lines. It stays out of `fullcycle`, and needs
# cargo-llvm-cov and the `llvm-tools` rustup component (`just doctor`
# checks both). `coverage-crates` covers the root workspace (core,
# platform, markdown, ui, app and the release tool). The gadget
# workspace has no coverage recipe. Like `test-workspace`, it builds and
# stages the gadgets first and requires their builds.

# Write test coverage reports for the Rust crates
coverage: coverage-crates

# Write test coverage reports for the root workspace (core, platform, markdown, ui, app).
# The clean comes first because a report built on top of earlier runs'
# leftovers in the llvm-cov target maps counts onto lines that no longer
# hold that code.
coverage-crates: build-gadgets stage-bundled-gadgets
    cargo llvm-cov clean --workspace
    TORCHSNAP_REQUIRE_GADGET_BUILDS=1 cargo llvm-cov --workspace --no-report
    cargo llvm-cov report --summary-only
    cargo llvm-cov report --html --output-dir target/coverage/crates
    cargo llvm-cov report --lcov --output-path target/coverage/crates/lcov.info

# The root workspace's compile check is `lint-workspace-clippy` in `just
# lint`: clippy compiles everything `cargo check` does, with the same
# targets and features, and running both makes each rebuild the
# workspace crates' metadata after the other. `check-workspace` stays as
# a recipe of its own for a quick compile without lints.

# Check compilation (WIT + WASM gadgets)
check: check-wit check-gadgets

# `torchsnap-core` and `torchsnap-platform` have no UI toolkit and no
# macOS-only code outside `cfg(target_os = "macos")`, so they must
# compile for Linux and Windows too. CI checks them on runners of both
# (`.github/workflows/ci.yml`); this recipe does it from one machine with
# `--target`. Both check the test code too (`--tests`). It needs both rustup targets and, because the crates'
# dependencies compile C code in build scripts, a C compiler for each
# target. Without `CC_<target>` set, the recipe lets `zig cc` stand in
# when zig is installed. It skips with a message when a target or a
# compiler is missing, and stays out of `fullcycle` for that reason.

# Check that core and platform compile for Linux and Windows
check-portable:
    #!/usr/bin/env bash
    set -euo pipefail
    targets="x86_64-unknown-linux-gnu x86_64-pc-windows-gnu"
    installed="$(rustup target list --installed)"
    for target in $targets; do
        if ! grep -qx "$target" <<<"$installed"; then
            echo "check-portable: skipped, run: rustup target add $target"
            exit 0
        fi
    done
    wrappers="$(mktemp -d)"
    trap 'rm -rf "$wrappers"' EXIT
    for target in $targets; do
        var="CC_${target//-/_}"
        if [ -z "${!var:-}" ]; then
            if ! command -v zig >/dev/null; then
                echo "check-portable: skipped, set $var to a C compiler for $target or install zig"
                exit 0
            fi
            # zig takes its own `-target`, so the `--target` cc-rs adds is dropped.
            zig_target="${target/unknown-/}"
            zig_target="${zig_target/pc-/}"
            cat >"$wrappers/cc-$target" <<EOF
    #!/bin/sh
    for arg in "\$@"; do
        shift
        case "\$arg" in --target=*) ;; *) set -- "\$@" "\$arg" ;; esac
    done
    exec zig cc -target $zig_target "\$@"
    EOF
            chmod +x "$wrappers/cc-$target"
            export "$var=$wrappers/cc-$target"
            printf '#!/bin/sh\nexec zig ar "$@"\n' >"$wrappers/ar-$target"
            chmod +x "$wrappers/ar-$target"
            export "AR_${target//-/_}=$wrappers/ar-$target"
        fi
    done
    for target in $targets; do
        echo "check-portable: $target"
        RUSTFLAGS="-D warnings" cargo check --tests -p torchsnap-base -p torchsnap-console -p torchsnap-storage -p torchsnap-settings -p torchsnap-host-api -p torchsnap-images -p torchsnap-network -p torchsnap-gadget-source -p torchsnap-caps -p torchsnap-gadget-runtime -p torchsnap-builtin-gadgets -p torchsnap-gadget-host -p torchsnap-core -p torchsnap-updates -p torchsnap-control -p torchsnap-install -p torchsnap-platform --target "$target"
    done

# Lint everything (Rust + rustdoc + WASM gadgets + shell scripts)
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

# Lint gadget crates (clippy, then rustdoc)
lint-gadgets: lint-gadgets-clippy lint-gadgets-docs

# Lint gadget crates with clippy (forces host target over the wasm32-wasip2 default)
lint-gadgets-clippy:
    cd gadgets && cargo clippy --workspace --all-targets --target "$(rustc -vV | sed -n 's|host: ||p')" -- -D warnings

# The same rustdoc check as `lint-workspace-docs`. The gadget crates have
# no target-specific code, so the host triple, the one clippy and the
# tests use, documents the same items as wasm32-wasip2.

# Build the gadget crates' docs, private items included, with rustdoc warnings denied (host target)
lint-gadgets-docs:
    cd gadgets && RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items --target "$(rustc -vV | sed -n 's|host: ||p')"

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
# `crates/torchsnap-gadget-runtime/tests/fixtures/` only produce test inputs and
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
