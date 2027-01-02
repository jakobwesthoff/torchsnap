# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# This file handles building WASM gadget crates. Each gadget in
# gadgets/ is a standalone Rust project that compiles to a .wasm
# component targeting wasm32-wasip2.

# The loops key off `manifest.toml` rather than `Cargo.toml` so the
# shared `gadget-sdk` workspace member (which has a `Cargo.toml` but no
# gadget manifest) is transparently skipped. Each recipe calls the next
# through this justfile and the working directory it runs in, so it
# works from any directory the caller names.

BUNDLED_DIR := "target/bundled-gadgets"

# Build all WASM gadgets
build-gadgets:
    #!/usr/bin/env bash
    set -euo pipefail
    for dir in gadgets/*/; do
        if [ -f "$dir/manifest.toml" ]; then
            name=$(basename "$dir")
            "{{ just_executable() }}" --justfile "{{ justfile() }}" --working-directory . build-gadget "$name"
        fi
    done

# Build and pack all WASM gadgets
bundle-gadgets:
    #!/usr/bin/env bash
    set -euo pipefail
    for dir in gadgets/*/; do
        if [ -f "$dir/manifest.toml" ]; then
            name=$(basename "$dir")
            "{{ just_executable() }}" --justfile "{{ justfile() }}" --working-directory . bundle-gadget "$name"
        fi
    done

# `cargo torchsnap build` (tools/cargo-torchsnap) builds the crate for
# `wasm32-wasip2`, copies the component to the path the manifest's
# `wasm` names, writes the gadget API of the SDK the crate resolves into
# the manifest and refuses a manifest the host would refuse. Authors
# outside this repository run the same command, installed with
# `cargo install --git`.

# Build a single WASM gadget by name
build-gadget name:
    cargo run --quiet --manifest-path "{{ justfile_directory() }}/Cargo.toml" \
        -p cargo-torchsnap --bin cargo-torchsnap -- build "gadgets/{{ name }}"

# `cargo torchsnap bundle` does what `cargo torchsnap build` does and
# packs `gadgets/<name>.torchsnap`.
#
# **Blacklist semantics**: every file under the gadget directory is
# included by default, except the build inputs `target/`, `Cargo.toml`,
# `Cargo.lock`, `.cargo/`, `src/`, `.gitignore` and `.git/` at its root
# and any `*.torchsnap` file. New manifest features that reference additional
# files (SQL migrations, asset bundles, fixture data) work without a
# change here, and no file the runtime loader expects is left out
# silently.

# Build a single WASM gadget by name and pack it into gadgets/<name>.torchsnap
bundle-gadget name:
    #!/usr/bin/env bash
    set -euo pipefail

    # The bangs archive ships its gitignored bang database as the offline
    # fallback; `tools/verify-bundle` fails a bundle without it.
    if [ "{{ name }}" = "app-torchsnap-bangs" ]; then
        "{{ just_executable() }}" --justfile "{{ justfile() }}" --working-directory . ensure-bang-data
    fi

    cargo run --quiet --manifest-path "{{ justfile_directory() }}/Cargo.toml" \
        -p cargo-torchsnap --bin cargo-torchsnap -- bundle "gadgets/{{ name }}"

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
# is also removed from the next bundle.

# Stage whitelisted gadgets into target/bundled-gadgets/ for the app bundle
[private]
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

    # Bundle each listed gadget, then stage the archives.
    # `bundle-gadget` is idempotent and handles WASM + packaging.
    archives=()
    for id in "${ids[@]}"; do
        "{{ just_executable() }}" --justfile "{{ justfile() }}" --working-directory . bundle-gadget "$id"
        archives+=("gadgets/$id.torchsnap")
    done
    tools/stage-bundled-archives "$stage" "${archives[@]}"

# A release ships the gadgets with the paths of the build machine replaced,
# as `bundle` does it for the program (ADR 58). The flags go to the
# gadgets' target alone: RUSTFLAGS would also rebuild `cargo torchsnap`
# and everything it shares with the app in `target/`. Cargo ignores the
# flags of a target when RUSTFLAGS is set, so it is cleared here. Only a
# release uses them, as cargo compiles the gadgets again whenever the
# flags change.

# Stage the gadgets of a release, built without the paths of this machine
[private]
stage-release-gadgets:
    #!/usr/bin/env bash
    set -euo pipefail
    # The checkout may lie below $HOME, so its remap comes last: rustc
    # applies the last matching prefix.
    export CARGO_TARGET_WASM32_WASIP2_RUSTFLAGS="--remap-path-prefix=$HOME=/home --remap-path-prefix=$PWD=/torchsnap"
    unset RUSTFLAGS
    "{{ just_executable() }}" --justfile "{{ justfile() }}" --working-directory . stage-bundled-gadgets

# Each fixture is a standalone wasm32-wasip2 crate under
# `crates/torchsnap-gadget-runtime/tests/fixtures/`; this recipe compiles them and copies the
# `.wasm` artifact to the gadget root directory (next to the fixture's
# Cargo.toml / README) where the tests look for it.
#
# The `.wasm` artifacts are committed to the repository — this recipe
# is only run by developers when a fixture's source changes or the
# shared WIT world is updated. CI runs the Rust test suite against the
# committed `.wasm`.

# Build the WASM test fixtures used by the torchsnap-gadget-runtime Rust tests
build-test-fixtures:
    #!/usr/bin/env bash
    set -euo pipefail
    for dir in crates/torchsnap-gadget-runtime/tests/fixtures/*/; do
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
    just wit-gadget-package \
        | awk 'NF { blank_run = 0 } !NF { blank_run++ } blank_run < 2' \
        | awk '{ lines[NR] = $0 } END { n = NR; while (n > 0 && lines[n] == "") n--; for (i = 1; i <= n; i++) print lines[i] }' \
        > "$wit/torchsnap-gadget.wit.new"
    mv "$wit/torchsnap-gadget.wit.new" "$wit/torchsnap-gadget.wit"

# Check WIT formatting without writing
[private]
fmt-check-wit:
    #!/usr/bin/env bash
    set -euo pipefail
    wit=gadgets/gadget-sdk/wit
    if ! diff -q <(wasm-tools component wit "$wit/deps/host/host.wit") "$wit/deps/host/host.wit" > /dev/null 2>&1; then
        echo "WIT not formatted: $wit/deps/host/host.wit"
        echo "Run 'just fmt-wit' to fix"
        exit 1
    fi
    root=$(just wit-gadget-package)
    if ! diff -q <(printf '%s\n' "$root") "$wit/torchsnap-gadget.wit" > /dev/null 2>&1; then
        echo "WIT not formatted: $wit/torchsnap-gadget.wit"
        echo "Run 'just fmt-wit' to fix"
        exit 1
    fi

# The gadget package as `wasm-tools` prints the whole WIT tree: everything
# before the host package, without the doc comment that leads it. The
# comment belongs to the host package's own file.
[private]
wit-gadget-package:
    #!/usr/bin/env bash
    set -euo pipefail
    wasm-tools component wit gadgets/gadget-sdk/wit/ | awk '
        /^package torchsnap:host@.* \{$/ { host = 1 }
        host { next }
        /^\/\/\// { held = held $0 "\n"; next }
        { printf "%s", held; held = ""; print }'

# The released copy of the gadget API, `gadgets/released-api/`, holds the
# contract of the last release: the WIT tree, the manifest schema and a
# corpus of manifests. Every `just test` compares the live
# contract with it (`crates/torchsnap-gadget-host/tests/api_compatibility`). The
# release commit makes the live contract the new copy.

# Check the live gadget API against the released copy, then make it the new copy
api-snapshot:
    #!/usr/bin/env bash
    set -euo pipefail
    release=gadgets/released-api

    # A change the list of accepted breaks does not cover stops here, with
    # both sides as they were; a new minor before 1.0 is a hard cut that
    # needs no entries (ADR 65). The test is named exactly and must be the one
    # that ran, and a released copy named in the environment (the release
    # guard's) does not stand in for the one in the tree.
    stage=$(mktemp -d "$release.stage.XXXXXX")
    log=$(mktemp)
    trap 'rm -rf "$stage" "$log"' EXIT
    if ! env -u TORCHSNAP_RELEASED_API cargo test -p torchsnap-gadget-host --test api_compatibility -- --exact \
        tests::the_contract_is_compatible_with_the_released_copy >"$log" 2>&1; then
        cat "$log" >&2
        exit 1
    fi
    if ! grep -q 'test result: ok. 1 passed' "$log"; then
        cat "$log" >&2
        echo "api-snapshot: the check did not run exactly one test" >&2
        exit 1
    fi

    just api-live-set "$stage"

    # Only the contract changes: the list of accepted breaks and the
    # README stay.
    rm -rf "$release/wit" "$release/manifests" "$release/manifest-schema.json"
    mkdir -p "$release"
    mv "$stage/wit" "$stage/manifests" "$stage/manifest-schema.json" "$release/"
    echo "api-snapshot: $release holds the live contract"

# Write the live contract into `dest` in the layout of the released copy:
# `wit/`, `manifest-schema.json` and `manifests/`
[private]
api-live-set dest:
    #!/usr/bin/env bash
    set -euo pipefail
    dest="{{ dest }}"
    cp -R gadgets/gadget-sdk/wit "$dest/wit"
    cp gadgets/gadget-manifest/manifest-schema.json "$dest/manifest-schema.json"

    # The corpus: every gadget's manifest, every fixture's, and the one that
    # uses every key. The check reads each with its `api` set to the host's.
    corpus="$dest/manifests"
    mkdir -p "$corpus/gadgets" "$corpus/fixtures" "$corpus/sdk-fixtures"
    for manifest in gadgets/*/manifest.toml; do
        cp "$manifest" "$corpus/gadgets/$(basename "$(dirname "$manifest")").toml"
    done
    for manifest in crates/torchsnap-gadget-runtime/tests/fixtures/*/manifest.toml; do
        cp "$manifest" "$corpus/fixtures/$(basename "$(dirname "$manifest")").toml"
    done
    # A fixture that exists to be refused is no manifest of a release.
    refused=" manifest-prefixes "
    sdk=gadgets/gadget-sdk/tests/fixtures
    while IFS= read -r manifest; do
        name=${manifest#"$sdk"/}
        name=${name%/manifest.toml}
        case "$refused" in *" $name "*) continue ;; esac
        cp "$manifest" "$corpus/sdk-fixtures/${name//\//-}.toml"
    done < <(find "$sdk" -name manifest.toml | sort)
    cp gadgets/gadget-manifest/tests/all-keys.toml "$corpus/all-keys.toml"
