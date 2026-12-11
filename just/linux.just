# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The Linux side of the recipes that `macos.just` defines for macOS.
# `fullcycle` names `bundle-smoke`, so every platform that runs it needs
# a recipe of that name.

# Stands in for the Linux bundle check until the Linux bundle exists
[linux]
bundle-smoke:
    @echo "bundle-smoke: no Linux bundle yet, skipped"
