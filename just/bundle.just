# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The files that go into the bundle of every platform: the mascot pack,
# the licence texts and the acknowledgements.

# The mascot pack `tools/bundle-app` copies into the bundle (ADR 67).
# `packaging/macos/resources.manifest` names the same path.
MASCOT_PACK := "target/mascot/mascots.pack"

# Pack the mascot set for the app bundle
[private]
stage-mascot-pack:
    tools/build-mascot-pack assets/mascot "{{ MASCOT_PACK }}"

# The Rust crates' licence texts as one file, shipped as
# `licenses/Rust-crates.txt` (ADR 104). `packaging/macos/resources.manifest`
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

# The `LINUX_...` variables are for `linux.just` and for the licence
# recipe below, so they are defined in the file that both need.
#
# The architecture of the Linux files, as `uname -m` spells it. It is the
# machine's, so the release container builds the files of the platform it
# runs as. `TORCHSNAP_LINUX_ARCH` names another one for a cross build,
# which needs a cross toolchain, the target's system libraries and a way
# to run the target's executables (the helper check runs the app).
LINUX_ARCH := env("TORCHSNAP_LINUX_ARCH", arch())
LINUX_CROSS_TARGET := if LINUX_ARCH == arch() { "" } else { LINUX_ARCH + "-unknown-linux-gnu" }
# Cargo builds into a directory per target only when it is given one.
LINUX_TARGET_ARGS := if LINUX_CROSS_TARGET == "" { "" } else { "--target " + LINUX_CROSS_TARGET }
LINUX_PROFILE_DIR := if LINUX_CROSS_TARGET == "" { "release" } else { LINUX_CROSS_TARGET + "/release" }
# rustc links x86_64 Linux with its own lld, and aarch64 with the system's
# GNU ld. GNU ld keeps a library as NEEDED when only discarded code refers
# to it (libfreetype, through GPUI's font-kit), so the aarch64 release is
# linked with lld as well and needs the same libraries as x86_64.
LINUX_LINK_FLAGS := if LINUX_ARCH == "aarch64" { "-C link-arg=-fuse-ld=lld" } else { "" }
# The crate licences are those of the target the app is built for.
LINUX_LICENCE_ARGS := if LINUX_CROSS_TARGET == "" { "" } else { "--app-target " + LINUX_CROSS_TARGET }

# Collect the licence texts of the shipped Rust crates; fails on a licence outside the allow-list
[private]
stage-rust-licences:
    cargo fetch --locked
    cargo fetch --locked --manifest-path gadgets/Cargo.toml
    tools/generate-licences --out "{{ RUST_LICENCES }}" {{ if os() == "linux" { LINUX_LICENCE_ARGS } else { "" } }}

# The notices and licence texts of the bundle as one file, shipped as
# `ACKNOWLEDGEMENTS.txt` and opened by the Settings link (ADR 105).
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

# The same for a release, whose gadgets are built without the paths of
# this machine
[private]
release-resources: stage-release-gadgets stage-mascot-pack stage-rust-licences stage-acknowledgements
