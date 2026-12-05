# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# This file handles launching the Torchsnap app for local development.

# Run Torchsnap from the checkout (debug build)
start *args:
    cargo run --package torchsnap-app --bin torchsnap -- {{ args }}

# A release binary run with cargo outside a bundle has no mascots or
# emblem, so this is the way to see a release build as users get it.

# Build the release bundle and open it (macOS)
[macos]
start-bundle: bundle
    open "{{ BUNDLE_OUT }}/Torchsnap.app"
