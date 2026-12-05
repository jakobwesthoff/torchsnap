# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The layout of Torchsnap's DMG window, read by dmgbuild (ADR 0080).
# dmgbuild runs this file with the `-D` values of `tools/build-dmg` in
# `defines`:
#
#   app         path of the `.app` bundle to put in the image
#   background  path of the window's background picture
#
# dmgbuild writes the window and icon positions straight into the
# image's `.DS_Store`, so building needs no Finder and no screen.

import os

app = defines["app"]
background = defines["background"]
app_name = os.path.basename(app)

# UDZO (zlib) is set explicitly: dmgbuild's own default is ULFO (LZFSE).
format = "UDZO"
filesystem = "HFS+"

files = [app]
symlinks = {"Applications": "/Applications"}

# The background is 640 x 468 points (`assets/dmg-background/README.md`).
# Finder's title bar takes 32 more, so the window is 640 x 500. Its
# origin only decides where the window first opens.
window_rect = ((200, 120), (640, 500))

default_view = "icon-view"
show_toolbar = False
show_status_bar = False
show_pathbar = False
show_sidebar = False

# Finder draws labels black on a background picture, so the picture is
# light under them. They sit 84 points below the icon centres for these
# sizes (`assets/dmg-background/README.md`).
icon_size = 128
text_size = 16
label_pos = "bottom"

# Icon centres in the content area. The picture leaves room for a
# campfire between them.
icon_locations = {
    app_name: (150, 250),
    "Applications": (490, 250),
}
