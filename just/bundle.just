# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The files that go into the bundle of every platform: the mascot pack,
# the licence texts and the acknowledgements.

# The mascot pack `tools/bundle-app` copies into the bundle (ADR 0027).
# `packaging/macos/resources.manifest` names the same path.
MASCOT_PACK := "target/mascot/mascots.pack"

# Pack the mascot set for the app bundle
[private]
stage-mascot-pack:
    tools/build-mascot-pack assets/mascot "{{ MASCOT_PACK }}"

# The Rust crates' licence texts as one file, shipped as
# `licenses/Rust-crates.txt` (ADR 0042). `packaging/macos/resources.manifest`
# names the same path.
RUST_LICENCES := "target/licences/rust-crates.txt"

# Install the cargo-about version pinned in packaging/licences
[private]
install-cargo-about:
    cargo install --locked cargo-about --features cli --version "$(tr -d '[:space:]' < packaging/licences/cargo-about-version)"

# cargo-about reads the metadata of every crate in the lock file, those
# of other platforms too, before it filters by target, and it runs
# offline. A build fetches only its own platform's crates, so the fetch
# comes first; it is a no-op once the cargo registry holds them.

# Collect the licence texts of the shipped Rust crates; fails on a licence outside the allow-list
[private]
stage-rust-licences:
    cargo fetch --locked
    cargo fetch --locked --manifest-path gadgets/Cargo.toml
    tools/generate-licences --out "{{ RUST_LICENCES }}"

# The notices and licence texts of the bundle as one file, shipped as
# `ACKNOWLEDGEMENTS.txt` and opened by the Settings link (ADR 0042).
# `packaging/macos/resources.manifest` names the same path. The separate
# licence files ship as well.
ACKNOWLEDGEMENTS := "target/acknowledgements/ACKNOWLEDGEMENTS.txt"

# Join the notices and licence texts into the file Settings opens; needs `stage-rust-licences` first
[private]
stage-acknowledgements:
    tools/compose-acknowledgements --out "{{ ACKNOWLEDGEMENTS }}" --rust-crates "{{ RUST_LICENCES }}"

# Everything the bundle takes besides the binary. The dependencies run
# in this order and once per invocation, so a recipe that needs the
# resources lists this one and the licences are never collected twice.

# Stage the gadgets, the mascot pack and the licence texts for the bundle
[private]
bundle-resources: stage-bundled-gadgets stage-mascot-pack stage-rust-licences stage-acknowledgements
