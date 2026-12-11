#!/usr/bin/env bash
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Remove what `install.sh` installed into ~/.local. The data of the app,
# its settings, gadget data and logs under `app.torchsnap` in the user's
# XDG directories, stays.
#
# Usage: ./uninstall.sh

set -euo pipefail

prefix="$HOME/.local"

rm -f "$prefix/bin/torchsnap" "$prefix/bin/torchsnap-helper-compile"
rm -rf "$prefix/share/torchsnap"
rm -f "$prefix/share/applications/app.torchsnap.desktop"
rm -f "$prefix/share/mime/packages/app.torchsnap.xml"
rm -f "$prefix"/share/icons/hicolor/*/apps/app.torchsnap.png
rm -f "$prefix/share/icons/hicolor/scalable/apps/app.torchsnap.svg"

if command -v update-desktop-database >/dev/null && [ -d "$prefix/share/applications" ]; then
    update-desktop-database "$prefix/share/applications" || true
fi
if command -v update-mime-database >/dev/null && [ -d "$prefix/share/mime" ]; then
    update-mime-database "$prefix/share/mime" || true
fi
if command -v gtk-update-icon-cache >/dev/null && [ -f "$prefix/share/icons/hicolor/index.theme" ]; then
    gtk-update-icon-cache -f -t "$prefix/share/icons/hicolor" || true
fi

echo "Torchsnap is removed from $prefix. Its data under app.torchsnap is untouched."
