# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# This file removes generated artifacts and temporary files.

# `cargo clean` empties `target/` of the root workspace, the bundles and
# release staging directory below it included. They are listed anyway:
# `target` can be a symlink or a mount that cargo leaves in place. The
# release binary is built outside the checkout (`just bundle`), in the
# directory the recipe computes the same way.

# Remove all build artifacts
clean:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo clean
    rm -rf gadgets/target
    rm -rf target/bundle target/bundle-smoke target/release-dist target/bundled-gadgets
    rm -rf "${TORCHSNAP_RELEASE_TARGET_DIR:-/private/tmp/torchsnap-release-$(id -u)-$(printf %s "$PWD" | shasum | cut -c1-8)}"
