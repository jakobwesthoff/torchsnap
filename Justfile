# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Torchsnap task runner — split into domain-specific files under just/.
# Run `just --list` to see all available recipes.

import 'just/install.just'
import 'just/release.just'
import 'just/gadgets.just'
import 'just/start.just'
import 'just/quality.just'
import 'just/assets.just'
import 'just/doctor.just'
import 'just/maintenance.just'
import 'just/workspace.just'
import 'just/bundle.just'
import 'just/macos.just'
import 'just/linux.just'
import 'just/linux-container.just'

# Show available recipes
default:
    @just --list
