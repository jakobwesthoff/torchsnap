# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Quality gates of the root Cargo workspace: `torchsnap-core`,
# `torchsnap-platform`, `torchsnap-ui` and `torchsnap-app`, the GPUI
# build of Torchsnap (ADR 0073). `quality.just` hangs each recipe into
# its aggregate, so `just fullcycle` runs them next to the Tauri,
# gadget and frontend gates until the removal package deletes those.

# Run the tests of the root workspace (core, platform, ui, app)
test-workspace:
    cargo test --workspace

# Check that the root workspace compiles, tests and examples included
check-workspace:
    cargo check --workspace --all-targets

# Lint the root workspace (clippy, then the colour-literal scan)
lint-workspace: lint-workspace-clippy lint-workspace-colours

# Lint the root workspace with clippy, including test targets
lint-workspace-clippy:
    cargo clippy --workspace --all-targets -- -D warnings

# Colours come from `Theme`, so a literal anywhere else in the GPUI
# crates is a colour the light and dark appearances cannot both get
# right. Tests are scanned too: a test that needs a colour reads it from
# the theme. `rg` exits 1 when nothing matches, which is the pass.

# Fail on colour literals outside the theme of the GPUI crates
lint-workspace-colours:
    #!/usr/bin/env bash
    set -uo pipefail
    rg --line-number \
        --glob '!crates/torchsnap-ui/src/theme/**' \
        '\b(rgba?|hsla?)\(|\b(Hsla|Rgba) \{' \
        crates/torchsnap-app crates/torchsnap-ui crates/torchsnap-platform
    case $? in
        0) echo "colour literals outside crates/torchsnap-ui/src/theme/" >&2; exit 1 ;;
        1) exit 0 ;;
        *) exit 2 ;;
    esac

# Format the root workspace (cargo fmt)
fmt-workspace:
    cargo fmt --all

# Check the root workspace's formatting
fmt-check-workspace:
    cargo fmt --all --check

# Run the GPUI build of Torchsnap from the checkout
start-gpui *args:
    cargo run --package torchsnap-app --bin torchsnap -- {{ args }}
