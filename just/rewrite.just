# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Quality gates of the root Cargo workspace: `torchsnap-core`,
# `torchsnap-platform`, `torchsnap-ui` and `torchsnap-app`, the GPUI
# build of Torchsnap (ADR 0073). `quality.just` hangs each recipe into
# its aggregate, so `just fullcycle` runs them next to the gadget gates.

# Run the tests of the root workspace (core, platform, ui, app)
test-workspace:
    cargo test --workspace

# Check that the root workspace compiles, tests and examples included
check-workspace:
    cargo check --workspace --all-targets

# Lint the root workspace (clippy in debug and release, then the colour-literal scan)
lint-workspace: lint-workspace-clippy lint-workspace-release lint-workspace-colours

# Lint the root workspace with clippy, including test targets
lint-workspace-clippy:
    cargo clippy --workspace --all-targets -- -D warnings

# The release profile compiles without `debug_assertions`, so code under
# `#[cfg(not(debug_assertions))]` is only checked here, and an import used
# only under `cfg(debug_assertions)` is unused in a release build. Library
# and binary targets are enough: test targets build in the debug profile.

# Lint the library and binary targets of the root workspace in the release profile
lint-workspace-release:
    cargo clippy --workspace --release -- -D warnings

# Colours come from `Theme` (or, for the few that only the app uses,
# `crates/torchsnap-app/src/tokens.rs`), so a literal anywhere else in the GPUI
# crates is a colour the light and dark appearances cannot both get
# right. Tests are scanned too: a test that needs a colour reads it from
# the theme. A struct literal is matched by its first field, so a
# function returning `Hsla` does not count as one. `rg` exits 1 when
# nothing matches, which is the pass.

# Fail on colour literals outside the theme of the GPUI crates
lint-workspace-colours:
    #!/usr/bin/env bash
    set -uo pipefail
    rg --line-number --multiline \
        --glob '!crates/torchsnap-ui/src/theme/**' \
        --glob '!crates/torchsnap-app/src/tokens.rs' \
        '\b(rgba?|hsla?)\(|\b(Hsla|Rgba)\s*\{\s*[hr]\s*:' \
        crates/torchsnap-app crates/torchsnap-ui crates/torchsnap-platform
    case $? in
        0) echo "colour literals outside crates/torchsnap-ui/src/theme/ and crates/torchsnap-app/src/tokens.rs" >&2; exit 1 ;;
        1) exit 0 ;;
        *) exit 2 ;;
    esac

# Format the root workspace (cargo fmt)
fmt-workspace:
    cargo fmt --all

# Check the root workspace's formatting
fmt-check-workspace:
    cargo fmt --all --check

# The screenshot tests of the stories and windows, light and dark, against
# the tracked references (`tests/references/` of each crate). Needs a Mac
# with Metal and stays out of `fullcycle` until the references held on a
# second machine (ARCH 9.1). Each run leaves the images it rendered, and
# the red-marked differences of a failure, in `target/screenshots/`.
test-visual:
    cargo test --package torchsnap-ui --features visual-tests --test visual
    cargo test --package torchsnap-app --lib screenshots

# Accept the current rendering as the references and delete the ones no
# story or window produces any more. Review the changed PNGs before
# committing. The app crate's tests that plant a change to prove the
# comparison fails are skipped, since an update would store the planted
# pixel as the reference.

# Accept the current rendering as the new references
test-visual-update:
    TORCHSNAP_UPDATE_REFERENCES=1 cargo test --package torchsnap-ui --features visual-tests --test visual every_story
    TORCHSNAP_UPDATE_REFERENCES=1 cargo test --package torchsnap-app --lib screenshots -- --skip a_changed_rendering --skip the_tolerance

# The control channel against the built binary, on a throw-away profile.
# The binary runs with `window-screenshot`, GPUI's `test-support` renderer,
# so `window.screenshot` works. It starts real GPUI processes and the tests
# open a launcher panel on screen, so one machine runs one at a time: the
# lock is a directory under /tmp, and a lock whose owner is gone is
# replaced. Parallel worktrees wait for each other instead of colliding on
# the menu bar and the screen.

# Run the control-channel integration test against the built binary
test-control:
    #!/usr/bin/env bash
    set -euo pipefail
    lock=/tmp/torchsnap-test-control.lock
    waited=0
    until mkdir "$lock" 2>/dev/null; do
        owner=$(cat "$lock/pid" 2>/dev/null || true)
        if [ -n "$owner" ] && ! kill -0 "$owner" 2>/dev/null; then
            echo "removing the lock of the dead process $owner" >&2
            rm -rf "$lock"
            continue
        fi
        if [ "$waited" -ge 900 ]; then
            echo "gave up waiting for the lock held by process ${owner:-unknown}" >&2
            exit 1
        fi
        echo "waiting for test-control to finish in process ${owner:-unknown}" >&2
        sleep 5
        waited=$((waited + 5))
    done
    trap 'rm -rf "$lock"' EXIT
    echo "$$" > "$lock/pid"
    cargo test --package torchsnap-app --features window-screenshot --test control -- --ignored --test-threads=1
