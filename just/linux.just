# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The Linux side of the recipes that `macos.just` defines for macOS:
# the install prefix of ADR 78 as `bundle` and `bundle-smoke`.
# `fullcycle` names `bundle-smoke`, so every platform that runs it needs
# a recipe of that name.

# The release binary is built with the same remap flags as on macOS, so
# the maintainer's home directory and the checkout stay out of every
# download. The Linux release is built in the container of
# `packaging/linux/Containerfile` (`just linux-container bundle`): the
# glibc of the machine that links the binary decides which systems run
# it, and `--check-glibc` fails a build on a newer one. The container
# sets `TORCHSNAP_RELEASE_TARGET_DIR` to a volume.

# Build the release binary and assemble the install prefix (Linux)
[linux]
bundle: bundle-resources
    #!/usr/bin/env bash
    set -euo pipefail

    checkout="$PWD"
    target_dir="${TORCHSNAP_RELEASE_TARGET_DIR:-$checkout/target/release-linux}"

    # The checkout may lie below $HOME, so its remap comes last: rustc
    # applies the last matching prefix.
    export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/home --remap-path-prefix=$checkout=/torchsnap"

    # One cargo call, so the helpers get the app's wasmtime features
    # (`just start` says why). The assembly takes them from the
    # binary's directory.
    helpers=$(tools/list-helpers --cargo-args)
    read -ra helpers <<< "$helpers"
    CARGO_TARGET_DIR="$target_dir" cargo build --release -p torchsnap-app --bin torchsnap "${helpers[@]}"

    tools/bundle-app --platform linux --binary "$target_dir/release/torchsnap" --out "{{ BUNDLE_OUT }}"
    tools/verify-bundle --platform linux "{{ BUNDLE_OUT }}/torchsnap" \
        --check-glibc --check-helpers --check-paths

# What `just fullcycle` ends with. It assembles a prefix from the debug
# binary and runs `tools/verify-bundle --platform linux` without
# `--check-glibc` and `--check-paths`: the debug binary links the glibc
# of this machine and carries the paths of this checkout. That catches a
# resource that the manifest or `required-files.txt` names but the
# checkout lacks, an executable with a library the install page does not
# list, and a broken desktop file, on every push. `--check-helpers` runs
# the app's check of its compile helper from the prefix. The prefix goes
# to its own directory, so `target/bundle` keeps the release prefix of
# the last `just bundle`.

# Assemble a debug prefix and check it (Linux)
[linux]
bundle-smoke: bundle-resources
    #!/usr/bin/env bash
    set -euo pipefail

    helpers=$(tools/list-helpers --cargo-args)
    read -ra helpers <<< "$helpers"
    cargo build -p torchsnap-app --bin torchsnap "${helpers[@]}"

    tools/bundle-app --platform linux --binary target/debug/torchsnap --out target/bundle-smoke
    tools/verify-bundle --platform linux target/bundle-smoke/torchsnap --check-helpers
