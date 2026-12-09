# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Signing and notarization of the Torchsnap.app that `just bundle` makes
# (ADR 0024). Without these recipes the bundle stays unsigned, which
# keeps lldb able to attach (ADR 0024). `APPLE_SIGNING_IDENTITY` defaults
# to `-`, an ad-hoc signature that Gatekeeper does not trust and Apple
# does not notarize. Credentials and their variables: `tools/notarize`.

# `BUNDLE_OUT` comes from `just/bundle.just`; `just --set BUNDLE_OUT <dir>`
# points the recipes at another bundle.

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

# Check the signatures and that the signed helpers run, e.g. `just verify-signed --stapled` (macOS)
[macos]
verify-signed *ARGS:
    tools/verify-bundle "{{ BUNDLE_OUT }}/Torchsnap.app" --signed --check-helpers {{ ARGS }}
