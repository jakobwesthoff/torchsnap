# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The Linux side of the recipes that `macos.just` defines for macOS:
# the install prefix of ADR 149 as `bundle` and `bundle-smoke`.
# `fullcycle` names `bundle-smoke`, so every platform that runs it needs
# a recipe of that name.

# The release binary is built with the same remap flags as on macOS, so
# the maintainer's home directory and the checkout stay out of every
# download. The Linux release is built in the container of
# `packaging/linux/Containerfile` (`just linux-container bundle`): the
# glibc of the machine that links the binary decides which systems run
# it. The image sets `TORCHSNAP_CHECK_GLIBC=1`, and with it the checks
# below add `--check-glibc`, which fails a build that needs a newer glibc
# than `packaging/linux/max-glibc`. Without it, on the user's own system,
# `bundle` and `tarball` build natively and run for that system. The
# container also sets `TORCHSNAP_RELEASE_TARGET_DIR` to a volume.

# Build the release binary and assemble the install prefix (Linux)
[linux]
bundle: release-resources
    #!/usr/bin/env bash
    set -euo pipefail

    checkout="$PWD"
    target_dir="${TORCHSNAP_RELEASE_TARGET_DIR:-$checkout/target/release-linux}"

    # The checkout may lie below $HOME, so its remap comes last: rustc
    # applies the last matching prefix.
    export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/home --remap-path-prefix=$checkout=/torchsnap {{ LINUX_LINK_FLAGS }}"

    # One cargo call, so the helpers get the app's wasmtime features
    # (`just start` says why). The assembly takes them from the
    # binary's directory.
    helpers=$(tools/list-helpers --cargo-args)
    read -ra helpers <<< "$helpers"
    CARGO_TARGET_DIR="$target_dir" cargo build --release {{ LINUX_TARGET_ARGS }} -p torchsnap-app --bin torchsnap "${helpers[@]}"

    tools/bundle-app --platform linux --binary "$target_dir/{{ LINUX_PROFILE_DIR }}/torchsnap" --out "{{ BUNDLE_OUT }}"
    glibc=()
    [ "${TORCHSNAP_CHECK_GLIBC:-}" = 1 ] && glibc=(--check-glibc)
    tools/verify-bundle --platform linux "{{ BUNDLE_OUT }}/torchsnap" \
        --arch {{ LINUX_ARCH }} "${glibc[@]}" --check-helpers --check-paths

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

# The tarball unpacks into one directory that has the layout of the
# install prefix and the two scripts of `packaging/linux`, so what
# `install.sh` copies below ~/.local is what `tools/verify-bundle`
# checked. The archive is made to be the same for the same commit: sorted
# entries, no owners, the commit's time (`SOURCE_DATE_EPOCH`, which
# `tools/linux-container` sets) and a gzip header without a name or a time.

# Pack the Linux bundle with its install and uninstall scripts as the tarball (Linux)
[linux]
tarball: bundle
    #!/usr/bin/env bash
    set -euo pipefail
    fail() { echo "tarball: $*" >&2; exit 1; }

    version=$(cargo metadata --no-deps --format-version 1 \
        | jq -r '.packages[] | select(.name == "torchsnap-app") | .version')
    [ -n "$version" ] || fail "no torchsnap-app version in cargo metadata"
    directory="Torchsnap-$version-{{ LINUX_ARCH }}"
    archive="{{ BUNDLE_OUT }}/Torchsnap-{{ LINUX_ARCH }}.tar.gz"

    scratch=$(mktemp -d)
    trap 'rm -rf "$scratch"' EXIT
    cp -a "{{ BUNDLE_OUT }}/torchsnap" "$scratch/$directory"
    install -m 755 packaging/linux/install.sh packaging/linux/uninstall.sh "$scratch/$directory/"

    rm -f "$archive"
    tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}" \
        -cf - -C "$scratch" "$directory" | gzip -n > "$archive"

    # What a user unpacks has to pass the checks of the bundle.
    mkdir "$scratch/unpacked"
    tar -xzf "$archive" -C "$scratch/unpacked"
    glibc=()
    [ "${TORCHSNAP_CHECK_GLIBC:-}" = 1 ] && glibc=(--check-glibc)
    tools/verify-bundle --platform linux "$scratch/unpacked/$directory" --arch {{ LINUX_ARCH }} "${glibc[@]}"
    echo "tarball: $archive"

# The AppImage is a squashfs of the bundle behind the runtime of the
# AppImage project (`packaging/linux/Containerfile` downloads it with
# appimagetool). `AppRun` starts the app, and the executable finds
# its resources from where the runtime mounted it (ADR 149). The icon and
# the desktop file sit at the top as the AppImage format demands. The
# file registers nothing on the system: Gear Lever or AppImageLauncher do
# that for users who want a menu entry.
APPIMAGE_RUNTIME := "/usr/local/share/type2-runtime-" + LINUX_ARCH

# Pack the Linux bundle as an AppImage (Linux, in the build container)
[linux]
appimage: bundle
    #!/usr/bin/env bash
    set -euo pipefail
    appimage="{{ BUNDLE_OUT }}/Torchsnap-{{ LINUX_ARCH }}.AppImage"
    scratch=$(mktemp -d)
    trap 'rm -rf "$scratch"' EXIT

    appdir="$scratch/Torchsnap.AppDir"
    mkdir "$appdir"
    cp -a "{{ BUNDLE_OUT }}/torchsnap" "$appdir/usr"
    ln -s usr/bin/torchsnap "$appdir/AppRun"
    cp packaging/linux/app.torchsnap.desktop "$appdir/"
    cp packaging/linux/icons/256x256/apps/app.torchsnap.png "$appdir/"
    ln -s app.torchsnap.png "$appdir/.DirIcon"

    # appimagetool names the runtime's architecture from ARCH. Without
    # AppStream data in the AppDir there is nothing to check.
    rm -f "$appimage"
    ARCH={{ LINUX_ARCH }} appimagetool --no-appstream --runtime-file "{{ APPIMAGE_RUNTIME }}" "$appdir" "$appimage"

    # What a user runs has to pass the checks of the bundle. The AppImage
    # unpacks itself without FUSE, so this works in the container.
    mkdir "$scratch/unpacked"
    absolute="$PWD/$appimage"
    (cd "$scratch/unpacked" && "$absolute" --appimage-extract >/dev/null)
    glibc=()
    [ "${TORCHSNAP_CHECK_GLIBC:-}" = 1 ] && glibc=(--check-glibc)
    tools/verify-bundle --platform linux "$scratch/unpacked/squashfs-root/usr" --arch {{ LINUX_ARCH }} "${glibc[@]}" --check-helpers

    echo "appimage: $appimage"

# The AppImage is the update archive of Linux, signed with the updater
# key as the macOS archive is. The signing command is the only process
# that sees the key and its password (`tools/with-release-env`). The
# signing tool checks its own signature against the public key and the
# version. Nothing else can check the file: a Linux install does not
# replace itself (ADR 61), so the app has no `--verify-update` for it.

# Sign the AppImage with the updater key (Linux, in the build container)
[linux]
update-archive: build-sign-update appimage
    #!/usr/bin/env bash
    set -euo pipefail
    fail() { echo "update-archive: $*" >&2; exit 1; }

    appimage="{{ BUNDLE_OUT }}/Torchsnap-{{ LINUX_ARCH }}.AppImage"
    version=$(cargo metadata --no-deps --format-version 1 \
        | jq -r '.packages[] | select(.name == "torchsnap-app") | .version')
    [ -n "$version" ] || fail "no torchsnap-app version in cargo metadata"

    rm -f "$appimage.sig"

    # The variables expand in the child, which has the credentials.
    # shellcheck disable=SC2016
    tools/with-release-env bash -c 'exec cargo run --release --quiet -p torchsnap-sign-update -- \
        --key-file "$TORCHSNAP_UPDATER_KEY_PATH" --version "$1" --file "$2" \
        --pubkey-file packaging/updater/pubkey.txt' _ "$version" "$appimage"
    [ -f "$appimage.sig" ] || fail "$appimage.sig not found"
    echo "update-archive: $appimage"
