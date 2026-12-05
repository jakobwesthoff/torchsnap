# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# This file handles building WASM gadget crates. Each gadget in
# gadgets/ is a standalone Rust project that compiles to a .wasm
# component targeting wasm32-wasip2.

# The loop keys off `manifest.toml` rather than `Cargo.toml` so the
# shared `gadget-sdk` workspace member (which has a `Cargo.toml` but no
# gadget manifest) is transparently skipped.

WASM_BUILD_DIR := "gadgets/target/wasm32-wasip2/release"
BUNDLED_DIR := "target/bundled-gadgets"

# Build all WASM gadgets
build-gadgets:
    #!/usr/bin/env bash
    set -euo pipefail
    for dir in gadgets/*/; do
        if [ -f "$dir/manifest.toml" ]; then
            name=$(basename "$dir")
            just build-gadget "$name"
        fi
    done

# Compiles the WASM binary and copies the artifact to the gadget root
# so DirectorySource can find it via the manifest's `wasm` path during
# development.

# Build a single WASM gadget by name
build-gadget name:
    #!/usr/bin/env bash
    set -euo pipefail
    dir="gadgets/{{ name }}"

    # The bangs gadget ships its gitignored bang database as the offline
    # fallback; `tools/verify-bundle` fails a bundle without it.
    if [ "{{ name }}" = "bangs" ]; then
        just ensure-bang-data
    fi

    # Run cargo from inside the gadget workspace so
    # `gadgets/.cargo/config.toml` (which sets the default
    # target to `wasm32-wasip2`) is picked up and we share
    # the workspace-level `gadgets/target/` build cache
    # across every gadget.
    (cd gadgets && cargo build --manifest-path "{{ name }}/Cargo.toml" --release)

    # Read the wasm filename from the manifest and copy the
    # built artifact to the gadget root directory.
    wasm_file=$(tools/toml-get "$dir/manifest.toml" gadget.wasm)
    # Cargo names the artifact after the crate name with
    # hyphens replaced by underscores.
    crate_name=$(tools/toml-get "$dir/Cargo.toml" package.name | tr '-' '_')
    src="{{ WASM_BUILD_DIR }}/${crate_name}.wasm"
    if [ -f "$src" ]; then
        cp "$src" "$dir/$wasm_file"
        echo "Copied $src → $dir/$wasm_file"
    else
        echo "Warning: expected artifact not found: $src"
        exit 1
    fi

    # The manifest names the gadget API of the WIT package the build
    # used, so the host can say "rebuild the gadget" instead of showing
    # a linker error when it meets a component for another API.
    tools/stamp-gadget-api "$dir/manifest.toml"

    just package-gadget "{{ name }}"

# Package a gadget directory into a .torchsnap zip archive.
#
# **Blacklist semantics**: every file under the gadget directory
# is included by default. The recipe excludes only known build
# artifacts and source files that shouldn't ship to users. This
# means new manifest features that reference additional files
# (e.g. SQL migrations, asset bundles, fixture data) work
# automatically — gadget authors don't need to update this
# recipe whenever they add a new file kind, and we can't
# silently leave a file out of the archive that the runtime
# loader expects to find.
#
# Excluded paths (build inputs and developer-only artifacts):
#
# - `target/`        — Rust build output, the compiled `.wasm`
#                       lives at the gadget root after
#                       `build-gadget` copies it there
# - `Cargo.toml`,
#   `Cargo.lock`     — Rust build manifests, not runtime config
# - `src/`           — Rust source, only the compiled binary
#                       ships
# - `.gitignore`,
#   `.git/`          — VCS metadata
# - `*.torchsnap`    — never include a stale archive in a new
#                       archive

# Package a gadget directory into a .torchsnap zip archive
package-gadget name:
    #!/usr/bin/env bash
    set -euo pipefail
    dir="gadgets/{{ name }}"

    # Sanity check: the WASM binary must exist at the path
    # the manifest declares, or the archive would hold a gadget
    # the host cannot run.
    wasm_file=$(tools/toml-get "$dir/manifest.toml" gadget.wasm)
    if [ ! -f "$dir/$wasm_file" ]; then
        echo "Error: WASM binary not found: $dir/$wasm_file"
        echo "Run 'just build-gadget {{ name }}' first"
        exit 1
    fi

    archive="gadgets/{{ name }}.torchsnap"

    # Remove any stale archive from a previous run before
    # packing. `zip -r` would otherwise update-in-place, which
    # leaves files from the previous run inside the archive
    # even if they no longer exist on disk.
    rm -f "$archive"

    # Pack everything under the gadget directory using `zip -r`,
    # excluding the blacklist patterns documented above. Paths
    # inside the archive are relative to the gadget root.
    cd "$dir"
    zip -r "../../$archive" . \
        -x 'target/*' \
        -x 'Cargo.toml' \
        -x 'Cargo.lock' \
        -x 'src/*' \
        -x '.gitignore' \
        -x '.git/*' \
        -x '*.torchsnap'

    echo "Packaged → $archive"

# Stage the curated set of bundled WASM gadgets into
# `target/bundled-gadgets/` so `tools/bundle-app` can copy them
# into the bundle's resources. The list comes from `gadgets/bundled.toml`:
# each entry must match a subdirectory under `gadgets/`.
#
# Behaviour:
#
# - Missing `bundled.toml` → stage zero gadgets and emit a
#   clear warning. A release built in this state still works
#   but ships no system gadgets.
# - Duplicate ids in `bundled.toml` → hard error so the
#   mistake surfaces at build time, not at runtime.
# - Listed gadget id that does not exist under `gadgets/` →
#   hard error with the offending id in the message.
#
# `tools/stage-bundled-archives` leaves the staging directory holding
# exactly the listed archives, so a gadget removed from `bundled.toml`
# is also removed from the next bundle. It keeps a staged archive whose
# content did not change, with its timestamp, so cargo does not
# recompile the app for a gadget build that changed nothing (ADR 68).

# Stage whitelisted gadgets into target/bundled-gadgets/ for the app bundle
stage-bundled-gadgets:
    #!/usr/bin/env bash
    set -euo pipefail

    stage="{{ BUNDLED_DIR }}"

    # list-bundled-gadgets handles the missing-file and empty-list
    # cases gracefully (warnings to stderr, empty stdout, exit 0).
    # Under `set -e`, a non-zero exit (duplicate id) propagates
    # immediately. The empty-string guard is needed because
    # `mapfile <<< ""` yields a one-element array of empty strings;
    # with no archive given, the staging tool empties the directory.
    ids_output=$(tools/list-bundled-gadgets gadgets/bundled.toml)
    if [ -z "$ids_output" ]; then
        tools/stage-bundled-archives "$stage"
        exit 0
    fi
    mapfile -t ids <<< "$ids_output"

    # Existence guard: fail early if `bundled.toml` names a
    # gadget that has no source under `gadgets/`.
    for id in "${ids[@]}"; do
        if [ ! -d "gadgets/$id" ]; then
            echo "Error: bundled.toml lists '$id' but gadgets/$id/ does not exist"
            exit 1
        fi
    done

    # Build each listed gadget, then stage the archives.
    # `build-gadget` is idempotent and handles WASM + packaging.
    archives=()
    for id in "${ids[@]}"; do
        just build-gadget "$id"
        archives+=("gadgets/$id.torchsnap")
    done
    tools/stage-bundled-archives "$stage" "${archives[@]}"
    just check-bundled-prefixes

# The host reserves the prefixes of the `[prefixes]` table in
# `gadgets/bundled.toml` before any bundled gadget runs. This compares
# the table with what each staged gadget describes, and fails on a
# gadget without a build instead of skipping it.

# Check the bundled prefix table against the staged bundled gadgets
check-bundled-prefixes:
    TORCHSNAP_REQUIRE_GADGET_BUILDS=1 cargo test -p torchsnap-core --test bundled_gadget_wasm the_bundled_prefix_table

# Cargo resolves the workspace from the `gadgets/` directory and
# `gadgets/.cargo/config.toml` supplies the wasm32-wasip2 target by
# default, so no explicit `--target` flag is needed here.

# Check every WASM gadget in the gadgets/ workspace (including gadget-sdk)
check-gadgets:
    cd gadgets && cargo check --workspace

# The `name` argument matches the gadget's *directory* name (e.g.
# `hello-world`), which differs from the crate name
# (`hello-world-gadget`); `--manifest-path` takes a path, so we stay
# directory-based for caller ergonomics.

# Check that a single WASM gadget compiles
check-gadget name:
    cd gadgets && cargo check --manifest-path "{{ name }}/Cargo.toml"

# Each fixture is a standalone wasm32-wasip2 crate under
# `crates/torchsnap-core/tests/fixtures/`; this recipe compiles them and copies the
# `.wasm` artifact to the gadget root directory (next to the fixture's
# Cargo.toml / README) where the tests look for it.
#
# The `.wasm` artifacts are committed to the repository — this recipe
# is only run by developers when a fixture's source changes or the
# shared WIT world is updated. CI runs the Rust test suite against the
# committed `.wasm`.

# Build the WASM test fixtures used by the torchsnap-core Rust tests
build-test-fixtures:
    #!/usr/bin/env bash
    set -euo pipefail
    for dir in crates/torchsnap-core/tests/fixtures/*/; do
        if [ ! -f "$dir/Cargo.toml" ]; then
            continue
        fi
        name=$(basename "$dir")
        echo "Building test fixture: $name"
        cargo build --manifest-path "$dir/Cargo.toml" --target wasm32-wasip2 --release

        # Resolve the target directory. These fixture crates sit
        # outside any workspace, so cargo writes their build
        # output to `$dir/target/` — next to the crate's own
        # Cargo.toml. The artifact filename matches the crate
        # name with hyphens replaced by underscores.
        crate_name=$(tools/toml-get "$dir/Cargo.toml" package.name | tr '-' '_')
        src="$dir/target/wasm32-wasip2/release/${crate_name}.wasm"

        # Read the wasm filename from the fixture's manifest so
        # the copy target matches whatever the fixture declares.
        wasm_file=$(tools/toml-get "$dir/manifest.toml" gadget.wasm)

        if [ -f "$src" ]; then
            cp "$src" "$dir/$wasm_file"
            echo "Copied $src → $dir/$wasm_file"
        else
            echo "Error: expected artifact not found: $src"
            exit 1
        fi
    done

# The WIT world lives under the `torchsnap-gadget-sdk` crate so the
# SDK owns both the `.wit` source and the generated bindings in one
# place.

# Validate that WIT definitions parse correctly
check-wit:
    wasm-tools component wit gadgets/gadget-sdk/wit/ > /dev/null

# The gadget package is the root of `gadgets/gadget-sdk/wit/` and the host
# package its dependency in `deps/host/`. `wasm-tools` cannot format the
# root file alone, since it imports the host package, so the root text is
# the part of the directory's output that comes before the dependency
# package.

# Format WIT definitions to canonical form
fmt-wit:
    #!/usr/bin/env bash
    set -euo pipefail
    wit=gadgets/gadget-sdk/wit
    wasm-tools component wit "$wit/deps/host/host.wit" -o "$wit/deps/host/host.wit"
    wasm-tools component wit "$wit/" \
        | awk '/^package torchsnap:host@.* \{$/ { exit } { print }' \
        | awk 'NF { blank_run = 0 } !NF { blank_run++ } blank_run < 2' \
        | awk '{ lines[NR] = $0 } END { n = NR; while (n > 0 && lines[n] == "") n--; for (i = 1; i <= n; i++) print lines[i] }' \
        > "$wit/torchsnap-gadget.wit.new"
    mv "$wit/torchsnap-gadget.wit.new" "$wit/torchsnap-gadget.wit"

# Check WIT formatting without writing
fmt-check-wit:
    #!/usr/bin/env bash
    set -euo pipefail
    wit=gadgets/gadget-sdk/wit
    if ! diff -q <(wasm-tools component wit "$wit/deps/host/host.wit") "$wit/deps/host/host.wit" > /dev/null 2>&1; then
        echo "WIT not formatted: $wit/deps/host/host.wit"
        echo "Run 'just fmt-wit' to fix"
        exit 1
    fi
    root=$(wasm-tools component wit "$wit/" | awk '/^package torchsnap:host@.* \{$/ { exit } { print }')
    if ! diff -q <(printf '%s\n' "$root") "$wit/torchsnap-gadget.wit" > /dev/null 2>&1; then
        echo "WIT not formatted: $wit/torchsnap-gadget.wit"
        echo "Run 'just fmt-wit' to fix"
        exit 1
    fi
