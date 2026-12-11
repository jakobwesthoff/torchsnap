# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Torchsnap.app and everything made from it: the bundle (ADR 0024), its
# signature and notarization, the styled DMG and the debug bundle that
# `fullcycle` checks.

# Where `bundle` leaves Torchsnap.app. `just --set BUNDLE_OUT <dir>`
# points the signing recipes at another bundle.
BUNDLE_OUT := "target/bundle"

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

# Signing and notarization of the Torchsnap.app that `just bundle` makes
# (ADR 0024). Without these recipes the bundle stays unsigned, which
# keeps lldb able to attach (ADR 0024). `APPLE_SIGNING_IDENTITY` defaults
# to `-`, an ad-hoc signature that Gatekeeper does not trust and Apple
# does not notarize. Credentials and their variables: `tools/notarize`.

# Sign Torchsnap.app with the hardened runtime and the entitlements of ADR 0017 (macOS)
[macos]
sign-bundle:
    #!/usr/bin/env bash
    set -euo pipefail

    app="{{ BUNDLE_OUT }}/Torchsnap.app"
    [ -d "$app" ] || { echo "no bundle at $app, run \`just bundle\` first" >&2; exit 1; }
    identity="${APPLE_SIGNING_IDENTITY:--}"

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

# Notarize Torchsnap.app and staple the ticket; skipped for ad-hoc or credential-less runs (macOS)
[macos]
notarize-app:
    #!/usr/bin/env bash
    set -euo pipefail

    app="{{ BUNDLE_OUT }}/Torchsnap.app"
    [ -d "$app" ] || { echo "no bundle at $app, run \`just bundle\` first" >&2; exit 1; }

    # The notary service takes a zip, a zip cannot carry the ticket, so
    # the ticket is stapled to the app itself.
    zip="$(mktemp -d)/Torchsnap.zip"
    trap 'rm -rf "$(dirname "$zip")"' EXIT
    ditto -c -k --keepParent "$app" "$zip"
    tools/notarize "$zip" --staple "$app"

# The styled DMG of an app bundle (ADR 0024). The layout is in
# `packaging/macos/dmg-settings.py`; `tools/build-dmg` runs dmgbuild
# through uv. `dmg` only builds the image; `sign-dmg` and `notarize-dmg`
# sign it and get it notarized, and `signed-dmg` runs the whole chain
# from the bundle to a DMG that Gatekeeper opens without a warning.

# Build the styled DMG of the unsigned bundle (`just bundle` makes it) (macOS)
[macos]
dmg app="target/bundle/Torchsnap.app" out="target/bundle/Torchsnap.dmg":
    tools/build-dmg --app "{{app}}" --out "{{out}}"

# Sign a DMG with the Developer ID in APPLE_SIGNING_IDENTITY (macOS)
[macos]
sign-dmg dmg="target/bundle/Torchsnap.dmg":
    #!/usr/bin/env bash
    set -euo pipefail

    [ -f "{{dmg}}" ] || { echo "no DMG at {{dmg}}, run \`just dmg\` first" >&2; exit 1; }
    # Gatekeeper ignores an ad-hoc signature on a disk image, so a DMG is
    # only worth signing with a Developer ID.
    identity="${APPLE_SIGNING_IDENTITY:--}"
    [ "$identity" != "-" ] || { echo "sign-dmg needs a Developer ID in APPLE_SIGNING_IDENTITY" >&2; exit 1; }
    codesign --force --timestamp --sign "$identity" "{{dmg}}"
    codesign --verify --strict "{{dmg}}"

# Notarize a signed DMG, staple its ticket and check that Gatekeeper accepts it (macOS)
[macos]
notarize-dmg dmg="target/bundle/Torchsnap.dmg":
    #!/usr/bin/env bash
    set -euo pipefail

    [ -f "{{dmg}}" ] || { echo "no DMG at {{dmg}}, run \`just dmg\` first" >&2; exit 1; }
    tools/notarize "{{dmg}}" --staple "{{dmg}}"
    grep -q 'source=Notarized Developer ID' < <(spctl -a -vv -t open --context context:primary-signature "{{dmg}}" 2>&1) \
        || { echo "Gatekeeper does not accept {{dmg}} as notarized" >&2; exit 1; }
    xcrun stapler validate -q "{{dmg}}" || { echo "{{dmg}} has no stapled ticket" >&2; exit 1; }

# Build, sign and notarize the bundle and its DMG from the working tree, with the credentials of release.env (macOS)
[macos]
signed-dmg:
    #!/usr/bin/env bash
    set -euo pipefail

    # The credential file is sourced in a subshell for the steps that
    # sign or notarize, so the build never sees the passwords or the
    # updater key's path, as in `release-build`.
    env_file="{{ RELEASE_ENV }}"
    [ -f "$env_file" ] || { echo "$env_file not found (see README, 'Releasing')" >&2; exit 1; }
    with_credentials() (
        set -a
        # shellcheck disable=SC1090
        source "$env_file"
        set +a
        "$@"
    )

    just bundle
    with_credentials just sign-bundle
    with_credentials just notarize-app
    just dmg
    with_credentials just sign-dmg
    with_credentials just notarize-dmg
    echo "Signed and notarized: {{ BUNDLE_OUT }}/Torchsnap.dmg ($(shasum -a 256 "{{ BUNDLE_OUT }}/Torchsnap.dmg" | cut -d' ' -f1))"
