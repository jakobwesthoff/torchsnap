# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The styled DMG of an app bundle (ADR 0024). The layout is in
# `packaging/macos/dmg-settings.py`; `tools/build-dmg` runs dmgbuild
# through uv. `dmg` only builds the image; `sign-dmg` and `notarize-dmg`
# sign it and get it notarized, and `signed-dmg` runs the whole chain
# from the bundle to a DMG that Gatekeeper opens without a warning.

# Build the styled DMG of the unsigned bundle (`just bundle` makes it)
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
