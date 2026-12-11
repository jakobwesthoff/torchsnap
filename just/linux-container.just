# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The Linux release is built in the Debian 12 container of
# `packaging/linux/Containerfile`, so that it links the oldest glibc it
# should run on. The `[linux]` recipes know nothing about containers:
# this recipe runs them in it, from any host with podman or Docker.

# Run recipes in the Linux build container, e.g. `just linux-container bundle`
[positional-arguments]
linux-container +recipes:
    tools/linux-container "$@"
