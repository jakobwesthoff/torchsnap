# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Torchsnap.app and everything made from it: the bundle (ADR 54), its
# signature and notarization, the styled DMG and the debug bundle that
# `fullcycle` checks.

# Where `bundle` leaves Torchsnap.app. `just --set BUNDLE_OUT <dir>`
# points the signing recipes at another bundle.
BUNDLE_OUT := "target/bundle"

# The release binary is built outside the home directory: the Metal
# shader compile and the build scripts write their working paths into
# the binary, and a path below $HOME would reach every download.
# `--remap-path-prefix` takes the home directory and the checkout out
# of the paths rustc embeds, and `stage-release-gadgets` does the same
# for the gadgets. `tools/verify-bundle --check-paths` fails
# on whatever remains, minus `packaging/macos/path-allowlist.txt`.
# `/private/tmp` is emptied by the system from time to time, and the
# next release build then compiles everything again.

# Build the release binary and assemble Torchsnap.app (macOS)
[macos]
bundle: release-resources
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
    CARGO_TARGET_DIR="$target_dir" cargo build --release -p torchsnap-app --bin torchsnap "${helpers[@]}"

    tools/bundle-app \
        --binary "$target_dir/release/torchsnap" \
        --version "$version" \
        --out "{{ BUNDLE_OUT }}"
    tools/verify-bundle "{{ BUNDLE_OUT }}/Torchsnap.app" --check-paths --check-helpers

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
bundle-smoke: bundle-resources
    #!/usr/bin/env bash
    set -euo pipefail

    MACOSX_DEPLOYMENT_TARGET="$(tr -d '[:space:]' < packaging/macos/min-macos)"
    export MACOSX_DEPLOYMENT_TARGET

    version=$(cargo metadata --no-deps --format-version 1 \
        | jq -r '.packages[] | select(.name == "torchsnap-app") | .version')
    [ -n "$version" ] || { echo "no torchsnap-app version in cargo metadata" >&2; exit 1; }

    helpers=$(tools/list-helpers --cargo-args)
    read -ra helpers <<< "$helpers"
    cargo build -p torchsnap-app --bin torchsnap "${helpers[@]}"

    tools/bundle-app \
        --binary target/debug/torchsnap \
        --version "$version" \
        --out target/bundle-smoke
    tools/verify-bundle target/bundle-smoke/Torchsnap.app --check-helpers

# Signing and notarization of the Torchsnap.app that `just bundle` makes
# (ADR 53). Each step is a recipe that depends on the one before it, so
# `just notarized-bundle` builds, signs and notarizes. The bundle stays
# unsigned when none of them runs, which keeps lldb able to attach
# (ADR 53). `APPLE_SIGNING_IDENTITY` defaults to `-`, an ad-hoc signature
# that Gatekeeper does not trust and Apple does not notarize.
# Credentials and their variables: `tools/notarize`.
#
# The release file reaches only the commands that need it, through
# `tools/with-release-env`: the signing identity, which is no secret, and
# the notary service's key for `tools/notarize`. Nothing the recipes
# build or run besides that sees a password.
#
# `just --set BUNDLE_OUT <dir>` points the recipes at another bundle, and
# `--no-deps` keeps them from building it.

# Sign Torchsnap.app with the hardened runtime and the entitlements of ADR 33, then verify it (macOS)
[macos]
signed-bundle: bundle
    #!/usr/bin/env bash
    set -euo pipefail

    app="{{ BUNDLE_OUT }}/Torchsnap.app"
    identity=$(tools/with-release-env bash -c 'printf %s "${APPLE_SIGNING_IDENTITY:--}"')

    # An ad-hoc signature has no certificate to timestamp with.
    timestamp=()
    if [ "$identity" != "-" ]; then
        timestamp=(--timestamp)
    fi

    # Nested code is signed before the bundle that seals it, and
    # `--deep` stays out of signing. The helpers of
    # `packaging/helpers.toml` are the only nested code. Each gets the
    # identifier of its table row and the hardened runtime, which
    # notarization requires of every executable, and no entitlements: it
    # maps no code it compiled.
    signing=$(tools/list-helpers --signing)
    while read -r executable identifier; do
        codesign --force --options runtime --identifier "$identifier" \
            "${timestamp[@]+"${timestamp[@]}"}" \
            --sign "$identity" "$app/Contents/MacOS/$executable"
    done <<< "$signing"

    codesign --force --options runtime \
        --entitlements packaging/macos/Entitlements.plist \
        "${timestamp[@]+"${timestamp[@]}"}" \
        --sign "$identity" "$app"
    codesign --verify --deep --strict "$app"
    tools/verify-bundle "$app" --signed --check-helpers

# Notarize Torchsnap.app and staple the ticket; skipped for ad-hoc or credential-less runs (macOS)
[macos]
notarized-bundle: signed-bundle
    #!/usr/bin/env bash
    set -euo pipefail

    app="{{ BUNDLE_OUT }}/Torchsnap.app"

    # The notary service takes a zip, a zip cannot carry the ticket, so
    # the ticket is stapled to the app itself.
    zip="$(mktemp -d)/Torchsnap.zip"
    trap 'rm -rf "$(dirname "$zip")"' EXIT
    ditto -c -k --keepParent "$app" "$zip"
    tools/with-release-env tools/notarize "$zip" --staple "$app"

# The styled DMG of the bundle (ADR 55). The layout is in
# `packaging/macos/dmg-settings.py`; `tools/build-dmg` runs dmgbuild
# through uv. It copies whatever state the bundle is in, so `signed-dmg`
# builds it after `notarized-bundle`.

# Build the styled DMG of the bundle, signed and notarized if a recipe before it did that (macOS)
[macos]
dmg: bundle
    tools/build-dmg --app "{{ BUNDLE_OUT }}/Torchsnap.app" --out "{{ BUNDLE_OUT }}/Torchsnap.dmg"

# `signed-dmg` is the one recipe that always needs a Developer ID. This
# check comes first among its dependencies, so a missing credential file
# or an ad-hoc identity fails before the release build starts.
[macos]
[private]
require-developer-id:
    #!/usr/bin/env bash
    set -euo pipefail

    identity=$(tools/with-release-env bash -c 'printf %s "${APPLE_SIGNING_IDENTITY:--}"')
    if [ "$identity" = "-" ]; then
        echo "signed-dmg needs a Developer ID in APPLE_SIGNING_IDENTITY or in the release file, see docs/releasing.md, 'Releasing'" >&2
        exit 1
    fi

# Sign the DMG with the Developer ID and notarize it; the bundle in it is signed and notarized too (macOS)
[macos]
signed-dmg: require-developer-id notarized-bundle dmg
    #!/usr/bin/env bash
    set -euo pipefail

    dmg="{{ BUNDLE_OUT }}/Torchsnap.dmg"
    identity=$(tools/with-release-env bash -c 'printf %s "${APPLE_SIGNING_IDENTITY:--}"')
    version=$(cargo metadata --no-deps --format-version 1 \
        | jq -r '.packages[] | select(.name == "torchsnap-app") | .version')

    # Gatekeeper ignores an ad-hoc signature on a disk image, so a DMG is
    # only worth signing with a Developer ID.
    codesign --force --timestamp --sign "$identity" "$dmg"
    codesign --verify --strict "$dmg"
    tools/with-release-env tools/notarize "$dmg" --staple "$dmg"
    tools/check-notarized "$dmg" --version "$version"
    echo "Signed and notarized: $dmg ($(shasum -a 256 "$dmg" | cut -d' ' -f1))"
