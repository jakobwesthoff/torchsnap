# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# This file handles launching the Torchsnap app for local development.

# The app starts its helpers from its own directory. The compile
# helper's engine hash covers wasmtime's features (`threads`, `gc` and
# others move it), and the app refuses a helper with another hash. Cargo
# unifies features within one call, so the app and the helpers are built
# in one, and the app it built is started directly: a `cargo run` of the
# app alone resolves the app's features only and may rebuild it with
# others.

# Run Torchsnap from the checkout (debug build)
[positional-arguments]
start *args:
    #!/usr/bin/env bash
    set -euo pipefail
    helpers=$(tools/list-helpers --cargo-args)
    read -ra helpers <<< "$helpers"
    cargo build -p torchsnap-app --bin torchsnap "${helpers[@]}"
    target_dir=$(cargo metadata --no-deps --format-version 1 | jq -r .target_directory)
    exec "$target_dir/debug/torchsnap" "$@"

# A release binary run with cargo outside a bundle has no mascots or
# emblem, so this is the way to see a release build as users get it.

# Build the release bundle and open it (macOS)
[macos]
start-bundle: bundle
    open "{{ BUNDLE_OUT }}/Torchsnap.app"
