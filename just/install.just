# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# This file fetches and installs all external dependencies needed to
# build the project: the Rust crates of the root workspace and of
# gadgets/, the generated assets and the pinned cargo-about that
# `just bundle-smoke`, and so `just fullcycle`, needs.

# Install all project dependencies
install: assets install-crates install-cargo-about

# The root workspace and the gadget workspace under `gadgets/` resolve
# independently because the two trees target different triples.

# Fetch Rust dependencies for the root and gadgets/ workspaces
install-crates:
    cargo fetch --locked --manifest-path Cargo.toml
    cargo fetch --locked --manifest-path gadgets/Cargo.toml
