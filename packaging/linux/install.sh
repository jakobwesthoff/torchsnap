#!/usr/bin/env bash
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Install Torchsnap for the current user into ~/.local, without root.
#
# The directory this script sits in has the layout of the install prefix
# (ADR 149), so `bin/` and `share/` are copied below ~/.local as they
# are. The app finds its resources from the place of its executable, so
# the copy needs no configuration. `uninstall.sh` removes what this
# script installs and leaves the app's data under `app.torchsnap`.
#
# Usage: ./install.sh

set -euo pipefail

source_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
prefix="$HOME/.local"

# The desktop file gets the executable's absolute path, since ~/.local/bin
# is not on every user's PATH. The Exec key quotes it with double
# quotes. These characters would need escapes of the desktop file's two
# layers or of sed, and no home directory is expected to have one.
case "$prefix" in
    *[\"\`\$\\\|\&]*) echo "install.sh: $prefix contains one of \" \` \$ \\ | &, which this script does not quote" >&2; exit 1 ;;
esac

# A running app keeps its old executable open and `cp` over it fails with
# "Text file busy", so each executable is copied under another name and
# renamed into place. The running process goes on with the old file until
# it restarts.
mkdir -p "$prefix/bin"
for executable in "$source_dir"/bin/*; do
    name="$(basename "$executable")"
    cp "$executable" "$prefix/bin/.$name.new"
    chmod 755 "$prefix/bin/.$name.new"
    mv -f "$prefix/bin/.$name.new" "$prefix/bin/$name"
done

# The resource directory is replaced as a whole, so a file that a newer
# version no longer ships does not stay behind.
mkdir -p "$prefix/share"
rm -rf "$prefix/share/.torchsnap.new"
cp -R "$source_dir/share/torchsnap" "$prefix/share/.torchsnap.new"
rm -rf "$prefix/share/torchsnap"
mv "$prefix/share/.torchsnap.new" "$prefix/share/torchsnap"

mkdir -p "$prefix/share/applications" "$prefix/share/mime/packages"
sed "s|^Exec=torchsnap |Exec=\"$prefix/bin/torchsnap\" |" \
    "$source_dir/share/applications/app.torchsnap.desktop" \
    > "$prefix/share/applications/app.torchsnap.desktop"
cp "$source_dir/share/mime/packages/app.torchsnap.xml" "$prefix/share/mime/packages/"
mkdir -p "$prefix/share/icons"
cp -R "$source_dir/share/icons/hicolor" "$prefix/share/icons/"

# Each cache is refreshed when its tool is there. A desktop without the
# tool does not need the cache or reads the files itself.
if command -v update-desktop-database >/dev/null; then
    update-desktop-database "$prefix/share/applications" || true
fi
if command -v update-mime-database >/dev/null; then
    update-mime-database "$prefix/share/mime" || true
fi
# gtk-update-icon-cache fails on a theme directory without an index.theme,
# which ~/.local/share/icons/hicolor usually is.
if command -v gtk-update-icon-cache >/dev/null && [ -f "$prefix/share/icons/hicolor/index.theme" ]; then
    gtk-update-icon-cache -f -t "$prefix/share/icons/hicolor" || true
fi

echo "Torchsnap is installed in $prefix. Start it from the applications menu or run $prefix/bin/torchsnap."
echo "Bind a keyboard shortcut of your desktop to $prefix/bin/torchsnap to toggle the launcher."
