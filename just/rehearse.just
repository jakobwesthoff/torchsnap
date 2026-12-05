# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Rehearsal of the self-update on this Mac: a throwaway key, a feed on
# 127.0.0.1 and two bundles below a scratch directory. It touches neither
# /Applications nor the real profile, and needs no password.
# `tools/update-rehearsal` has the steps and the variants.

# Rehearse an update, e.g. `just rehearse-update --fail bad-signature` (macOS)
[macos]
rehearse-update *ARGS:
    tools/update-rehearsal {{ ARGS }}
