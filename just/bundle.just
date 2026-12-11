# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Assembly of Torchsnap.app from the GPUI binary (ADR 0024). Signing,
# the DMG and the release recipes use the bundle this file makes.

# Where `bundle` leaves Torchsnap.app.
BUNDLE_OUT := "target/bundle"

# The mascot pack `tools/bundle-app` copies into the bundle (ADR 0027).
# `packaging/macos/resources.manifest` names the same path.
MASCOT_PACK := "target/mascot/mascots.pack"

# Pack the mascot set for the app bundle
stage-mascot-pack:
    tools/build-mascot-pack assets/mascot "{{ MASCOT_PACK }}"

# The Rust crates' licence texts as one file, shipped as
# `licenses/Rust-crates.txt` (ADR 0042). `packaging/macos/resources.manifest`
# names the same path.
RUST_LICENCES := "target/licences/rust-crates.txt"

# Install the cargo-about version pinned in packaging/licences
install-cargo-about:
    cargo install --locked cargo-about --features cli --version "$(tr -d '[:space:]' < packaging/licences/cargo-about-version)"

# cargo-about reads the metadata of every crate in the lock file, those
# of other platforms too, before it filters by target. A build fetches
# only its own platform's crates, so the fetch comes first; it is a
# no-op once the cargo registry holds them.

# Collect the licence texts of the shipped Rust crates; fails on a licence outside the allow-list
stage-rust-licences:
    cargo fetch --locked
    cargo fetch --locked --manifest-path gadgets/Cargo.toml
    tools/generate-licences --out "{{ RUST_LICENCES }}"

# The notices and licence texts of the bundle as one file, shipped as
# `ACKNOWLEDGEMENTS.txt` and opened by the Settings link (ADR 0042).
# `packaging/macos/resources.manifest` names the same path. The separate
# licence files ship as well.
ACKNOWLEDGEMENTS := "target/acknowledgements/ACKNOWLEDGEMENTS.txt"

# Join the notices and licence texts into the file Settings opens; needs `stage-rust-licences` first
stage-acknowledgements:
    tools/compose-acknowledgements --out "{{ ACKNOWLEDGEMENTS }}" --rust-crates "{{ RUST_LICENCES }}"

# The release binary is built outside the home directory: the Metal
# shader compile and the build scripts write their working paths into
# the binary, and a path below $HOME would reach every download.
# `--remap-path-prefix` takes the home directory and the checkout out
# of the paths rustc embeds. `tools/verify-bundle --check-paths` fails
# on whatever remains, minus `packaging/macos/path-allowlist.txt`.
# `/private/tmp` is emptied by the system from time to time, and the
# next release build then compiles everything again.

# Build the release binary and assemble Torchsnap.app (macOS)
[macos]
bundle:
    #!/usr/bin/env bash
    set -euo pipefail

    checkout="$PWD"
    target_dir="${TORCHSNAP_RELEASE_TARGET_DIR:-/private/tmp/torchsnap-release-$(id -u)-$(printf %s "$checkout" | shasum | cut -c1-8)}"
    case "$target_dir" in
        "$HOME"/*) echo "TORCHSNAP_RELEASE_TARGET_DIR must be outside \$HOME: $target_dir" >&2; exit 1 ;;
    esac

    # Any local account can predict the default name in the shared
    # /private/tmp. Cargo must not build in a directory another account
    # created or can write: it could swap the binary or a library before
    # they are packed into the bundle.
    tools/private-dir "$target_dir" || {
        echo "set TORCHSNAP_RELEASE_TARGET_DIR to a directory of your own outside \$HOME, or remove $target_dir as its owner" >&2
        exit 1
    }

    # The checkout lies below $HOME, so its remap comes last: rustc
    # applies the last matching prefix.
    export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/home --remap-path-prefix=$checkout=/torchsnap"
    MACOSX_DEPLOYMENT_TARGET="$(tr -d '[:space:]' < packaging/macos/min-macos)"
    export MACOSX_DEPLOYMENT_TARGET

    version=$(cargo metadata --no-deps --format-version 1 \
        | jq -r '.packages[] | select(.name == "torchsnap-app") | .version')
    [ -n "$version" ] || { echo "no torchsnap-app version in cargo metadata" >&2; exit 1; }

    # One cargo call, so the helpers get the app's wasmtime features
    # (`just start` says why). The assembly takes them from the
    # binary's directory.
    helpers=$(tools/list-helpers --cargo-args)
    read -ra helpers <<< "$helpers"
    just stage-bundled-gadgets
    just stage-mascot-pack
    CARGO_TARGET_DIR="$target_dir" cargo build --release -p torchsnap-app --bin torchsnap "${helpers[@]}"

    # After the builds: the generation reads licence texts from the cargo
    # registry only, which the builds have filled.
    just stage-rust-licences
    just stage-acknowledgements

    tools/bundle-app \
        --binary "$target_dir/release/torchsnap" \
        --version "$version" \
        --out "{{ BUNDLE_OUT }}"
    tools/verify-bundle "{{ BUNDLE_OUT }}/Torchsnap.app" --check-paths --check-helpers

# Check an assembled bundle, for example `just bundle-verify --signed` (macOS)
[macos]
bundle-verify *ARGS:
    tools/verify-bundle "{{ BUNDLE_OUT }}/Torchsnap.app" {{ ARGS }}

# What `just fullcycle` ends with. It assembles an unsigned bundle from
# the debug binary and the gadgets of `gadgets/bundled.toml`, then runs
# `tools/verify-bundle` without `--signed` and `--check-paths`: the debug
# binary carries the paths of this checkout, and nothing is signed. That
# catches a broken Info.plist template, a resource that the manifest or
# `required-resources.txt` names but the checkout lacks, and an
# executable with the wrong architecture or deployment target, on every
# push. `--check-helpers` runs the app's check of its compile helper in
# the bundle. The bundle goes to its own directory, so `target/bundle` keeps
# the release bundle of the last `just bundle`. The debug build shares
# `target/` with the tests, which have compiled most of it already.

# Assemble an unsigned debug bundle and check it (macOS)
[macos]
bundle-smoke:
    #!/usr/bin/env bash
    set -euo pipefail

    MACOSX_DEPLOYMENT_TARGET="$(tr -d '[:space:]' < packaging/macos/min-macos)"
    export MACOSX_DEPLOYMENT_TARGET

    version=$(cargo metadata --no-deps --format-version 1 \
        | jq -r '.packages[] | select(.name == "torchsnap-app") | .version')
    [ -n "$version" ] || { echo "no torchsnap-app version in cargo metadata" >&2; exit 1; }

    helpers=$(tools/list-helpers --cargo-args)
    read -ra helpers <<< "$helpers"
    just stage-bundled-gadgets
    just stage-mascot-pack
    cargo build -p torchsnap-app --bin torchsnap "${helpers[@]}"

    # After the builds: the generation reads licence texts from the cargo
    # registry only, which the builds have filled.
    just stage-rust-licences
    just stage-acknowledgements

    tools/bundle-app \
        --binary target/debug/torchsnap \
        --version "$version" \
        --out target/bundle-smoke
    tools/verify-bundle target/bundle-smoke/Torchsnap.app --check-helpers
