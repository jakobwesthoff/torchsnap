# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Quality gates and tests of the root Cargo workspace: the host crates,
# `torchsnap-platform`, `torchsnap-markdown`, `torchsnap-ui` and
# `torchsnap-app` (ADR 0033).
# `quality.just` hangs each recipe into its aggregate, so `just fullcycle`
# runs them next to the gadget gates.

# The interface gate of `torchsnap-gadget-runtime` and its
# `tests/bundled_gadget_wasm.rs` load
# the gadgets as `just build-gadgets` builds them and as
# `just stage-bundled-gadgets` stages them. Both run first, so the tests
# never meet a build from before a WIT change; cargo and the staging tool
# leave unchanged gadgets alone. `TORCHSNAP_REQUIRE_GADGET_BUILDS=1` turns
# the tests' skip of a gadget without a build into a failure, so a build
# step that left nothing behind cannot pass as a run that loaded no gadget.

# The workspace's tests run under cargo-nextest (ADR 0051), which runs
# the tests of all test executables side by side instead of one
# executable after another. `tools/nextest` leaves kache's test runner out
# for it. nextest runs no doctests, so cargo runs those after it. Every
# test runs even after one fails, so one run shows every failure.

# Run the tests of the root workspace (core, platform, markdown, ui, app) against a fresh gadget build
test-workspace: build-gadgets stage-bundled-gadgets
    TORCHSNAP_REQUIRE_GADGET_BUILDS=1 tools/nextest run --workspace --no-fail-fast
    TORCHSNAP_REQUIRE_GADGET_BUILDS=1 cargo test --workspace --doc

# A change reaches the crates that depend on it. `rdeps(...)` selects the
# tests of those crates, and `--workspace` keeps the workspace's feature
# resolution, so the selection builds nothing that `just test-workspace`
# would not. The gadgets are not built first: a gadget test without a
# build skips, which `just test-workspace` turns into a failure.

# Run the tests of the named crates and of every crate that depends on them, e.g. `just test-affected torchsnap-ui`
[positional-arguments]
test-affected +crates:
    #!/usr/bin/env bash
    set -euo pipefail
    filter=""
    for crate in "$@"; do
        filter+="${filter:+ | }rdeps($crate)"
    done
    tools/nextest run --workspace --no-fail-fast -E "$filter"

# The three recipes below build only the test executable a run needs.
# `cargo test --workspace` links every test executable downstream of an
# edit. `--workspace --test <name>` builds one and keeps the workspace's
# feature resolution; `-p <crate>` resolves the features of that package
# alone, and in a worktree that has not built them yet it compiles much
# of the dependency graph once. A test may be a file or a directory
# (`tests/architecture/main.rs`) in any package, so a name cargo does not
# know is left to cargo's own error.

# Run one integration test of the root workspace, e.g. `just test-target crash_hook`
[positional-arguments]
test-target name *args:
    #!/usr/bin/env bash
    set -euo pipefail
    name="$1"
    shift
    cargo test --workspace --test "$name" "$@"

# Run the unit tests of one crate, e.g. `just test-unit torchsnap-ui keys::`
[positional-arguments]
test-unit crate *args:
    #!/usr/bin/env bash
    set -euo pipefail
    crate="$1"
    shift
    cargo test -p "$crate" --lib "$@"

# Build once, then run the named tests `runs` times, e.g. `just test-repeat 10 torchsnap-base paths::tests::platform_resolves_known_variables`
[positional-arguments]
test-repeat runs target-or-crate +names:
    tools/test-repeat "$@"

# Check that the root workspace compiles, tests and examples included
check-workspace:
    cargo check --workspace --all-targets

# Lint the root workspace (clippy in debug and release, the colour-literal scan, the test-support check, then rustdoc)
lint-workspace: lint-workspace-clippy lint-workspace-release lint-workspace-colours lint-workspace-test-features lint-workspace-docs

# Lint the root workspace with clippy, including test targets
lint-workspace-clippy:
    cargo clippy --workspace --all-targets -- -D warnings

# The release profile compiles without `debug_assertions`, so code under
# `#[cfg(not(debug_assertions))]` is only checked here, and an import used
# only under `cfg(debug_assertions)` is unused in a release build. Library
# and binary targets are enough: test targets build in the debug profile.
# It also lints the libraries without the test features, which the
# debug pass turns on. It builds the dependency graph in a profile of its
# own, so a gate that picks steps by the diff may leave it out when no
# changed file names `debug_assertions`, and run it once per round.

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

# The `test-support` features of `torchsnap-gadget-services`,
# `torchsnap-base`, `torchsnap-gadget-runtime`, `torchsnap-storage` and
# `torchsnap-builtin-gadgets` build test seams into
# code that guards the gadget sandbox (a filesystem cap that reads below a
# test root, a command cap with a test's search path, a plain connection
# past the guards of a gadget's database, a settings store that never
# touches the disk, a recording host, a mark for a hung decode job, a
# metadata service that fetches from a test server, manifest and archive
# builders, console handles, a clock moved by hand, a compile in the
# app's own process, a short migration
# limit, a clipboard gadget that watches no clipboard), so only
# dev-dependencies may turn them on. `cargo tree` without
# dev edges resolves features the way a build of the app does, here for
# every target and with every feature of the other members on, so no
# feature of theirs may forward one of these either. The crate itself is
# left out, since `--all-features` would turn on its own `test-support`.

# Fail when a build without dev-dependencies enables a crate's test-support feature
lint-workspace-test-features:
    #!/usr/bin/env bash
    set -euo pipefail
    for crate in torchsnap-gadget-services torchsnap-gadget-runtime torchsnap-base torchsnap-storage torchsnap-builtin-gadgets; do
        tree="$(cargo tree --workspace --exclude "$crate" --all-features --edges normal,build --target all --invert "$crate" --format '{p} [{f}]' --prefix none)"
        first="$(sed -n 1p <<<"$tree")"
        case "$first" in
            "$crate "*) ;;
            *) echo "cargo tree did not list $crate first: $first" >&2; exit 2 ;;
        esac
        # The line ends in the bracketed, comma-separated feature list. The
        # path before it is the checkout's, which may hold any name.
        features="${first##* [}"
        case ",${features%]}," in
            *,test-support,*) echo "$crate is built with test-support outside dev-dependencies: $first" >&2; exit 1 ;;
        esac
    done

# Rustdoc reports broken or redundant doc links and malformed doc markup
# as warnings, which no compile or clippy run shows. Most docs of these
# crates are on private items, so they are documented too. The crates
# allow `rustdoc::private_intra_doc_links` in their manifests.

# Build the root workspace's docs, private items included, with rustdoc warnings denied
lint-workspace-docs:
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items

# Format the root workspace (cargo fmt)
fmt-workspace:
    cargo fmt --all

# Check the root workspace's formatting
fmt-check-workspace:
    cargo fmt --all --check

# The screenshot tests of the stories and windows, light and dark, against
# the tracked references (`tests/references/` of each crate), as nextest
# runs them in `just test`. The filter is the one `.config/nextest.toml`
# puts in its test group. Each run leaves the images it rendered, and the
# red-marked differences of a failure, in `target/screenshots/`.

# Run only the screenshot tests
test-visual:
    tools/nextest run --workspace --no-fail-fast -E 'binary(visual) | test(screenshots) | test(under_a_parent)'

# Accept the current rendering as the references and delete the ones no
# story or window produces any more. Review the changed PNGs before
# committing. The tests that plant a change to prove the comparison fails
# are left out, since an update would store the planted pixel as the
# reference. The ui crate's `every_story_matches_its_references` is the
# one test that prunes the references of stories that are gone.

# Accept the current rendering as the new references
test-visual-update:
    TORCHSNAP_UPDATE_REFERENCES=1 tools/nextest run --workspace --no-fail-fast -E '(binary(visual) & test(every_story_matches_its_references)) | ((test(screenshots) | test(under_a_parent)) - test(a_changed_rendering) - test(the_tolerance))'

# The docs gallery renders the pictures of the UI kit reference with the
# visual tests' renderer. Its tests are ignored, so `just test` and
# `just test-visual` leave them out, and they compare nothing: the
# pictures go to `TORCHSNAP_DOCS_GALLERY_DIR` (default
# `target/docs-gallery/`). The directory must be absolute, since the
# tests run in the app crate's directory.
#
# The pictures of the gadgets' rows and views run the gadgets as built:
# the bundled ones as `stage-bundled-gadgets` stages them and ZeroTier as
# `build-gadget` packs it. A scene whose gadget has no build fails, so the
# recipe builds them first and a run cannot show an older gadget than the
# source.

# Render the docs gallery's pictures, light and dark, into TORCHSNAP_DOCS_GALLERY_DIR
docs-gallery: stage-bundled-gadgets (build-gadget "zerotier")
    tools/nextest run -p torchsnap-app --run-ignored only -E 'test(docs_gallery)'

# Render only the website's gadget pictures into TORCHSNAP_DOCS_GALLERY_DIR/web-gadgets/
docs-gallery-web: stage-bundled-gadgets
    tools/nextest run -p torchsnap-app --run-ignored only -E 'test(docs_gallery_web)'

# The crate picture of docs/development.md: the crates in layers, from
# `cargo metadata`, laid out by Graphviz's `dot`. The repository does not
# pin Graphviz, so its SVG is tracked with the DOT source (ADR 30).

# Redraw the crate picture in docs/development/ (needs Graphviz)
docs-crate-pictures:
    tools/draw-crates > docs/development/crates.dot
    dot -Tsvg docs/development/crates.dot -o docs/development/crates.svg

# The control channel against the built binary, on a throw-away profile.
# The binary runs with `window-screenshot`, GPUI's `test-support` renderer,
# so `window.screenshot` works. It starts real GPUI processes and the tests
# open a launcher panel on screen, so one machine runs one at a time:
# `tools/with-lock` holds a lock on a file in the per-user temporary
# directory, which the kernel frees when the run ends or is killed. No
# other account can create a name there. Parallel worktrees wait for each
# other instead of colliding on the menu bar and the screen.

# The instances the tests start look for their helpers next to the app
# binary, and a gadget that needs a compile fails to start without the
# compile helper. The helper joins the same `cargo test` call through its
# own integration test, since a test build compiles only the harness of a
# `--bin` and builds a package's binaries only for its integration tests.
# Its tests are not `#[ignore]`d, so `--ignored` leaves them out. One call
# keeps the engine hash of app and helper equal, see `just/start.just`.

# Run the control-channel integration test against the built binary
[macos]
test-control:
    tools/with-lock --timeout 900 "$(getconf DARWIN_USER_TEMP_DIR)torchsnap-test-control.flock" -- \
        cargo test --package torchsnap-app --features torchsnap-app/window-screenshot --test control \
        --package torchsnap-helper-compile --test helper_bin \
        -- --ignored --test-threads=1
