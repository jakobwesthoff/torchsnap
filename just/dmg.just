# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The styled DMG of an app bundle (ADR 0087). The layout is in
# `packaging/macos/dmg-settings.py`; `tools/build-dmg` runs dmgbuild
# through uv. The image is not signed or notarized here.

# Build the styled DMG of the unsigned bundle (`just bundle release` makes it)
dmg app="target/bundle/Torchsnap.app" out="target/bundle/Torchsnap.dmg":
    tools/build-dmg --app "{{app}}" --out "{{out}}"
