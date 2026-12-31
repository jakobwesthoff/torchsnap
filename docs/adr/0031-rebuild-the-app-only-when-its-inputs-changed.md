# 31. Rebuild the app only when its inputs changed

Date: 2026-10-23

## Status

Accepted

Amended by [24. Assemble, sign, notarize and package the macOS release as one Apple silicon DMG and publish releases locally](0024-assemble-sign-notarize-and-package-the-macos-release-as-one-apple-silicon-dmg-and-publish-releases-locally.md): a release build compiles into a target directory in `/private/tmp`, so it compiles everything again when the system empties that folder.

## Context

Cargo compares timestamps of the files a build script or the compiler reads. A
bundle build copies the bundled gadget archives into a staging directory. The
archives are not byte-reproducible: `zip` stores every entry's mtime and each
gadget build rewrites its files. A staging step that copies every archive
therefore makes every file newer than the last compile, and cargo rebuilds the
app although no gadget changed. The binary also carries the git hash it was
built from, so a build script has to run again when `HEAD` moves.

## Decision

`tools/stage-bundled-archives` stages the archives and leaves the staging
directory holding exactly the given ones. It keeps a staged archive, with its
timestamp, when the new archive holds the same entry names with the same
decompressed bytes, and copies it otherwise. An archive that cannot be read
counts as different and is copied. It removes every other entry from the
staging directory, so a gadget removed from `gadgets/bundled.toml` leaves the
next bundle. `just stage-bundled-gadgets` runs it, and `just bundle` always
stages the bundled gadgets.

`crates/torchsnap-app/build.rs` hands the binary `TORCHSNAP_GIT_HASH` and
reruns when git's `HEAD`, the branch ref it names, `packed-refs` or the
worktree's `logs/HEAD` change, in debug and in release builds, so the hash tells
which binary a test talks to.

## Consequences

A bundle build in which no bundled gadget changed does not compile the app.
