# 73. Rebuild the app only when its inputs changed

Date: 2026-10-23

## Status

Accepted

## Context

Compiling the app takes long, so a build should do it only when something
changed that ends up in the binary. Cargo decides this by the timestamps of
the files that go into a build.

One thing in the binary comes from no source file: the hash of the git
commit it was built from. Cargo does not know which files tell that hash, so
by itself it would leave an old one in the binary.

The gadgets that ship with the app are built by `just bundle` as well, which
puts the finished app together. They are archives that lie beside the binary
in the bundle and are no part of it.

## Decision

The app is compiled again when its code or the checked-out git commit
changed, and not for a change in a gadget.

**The commit.** The app's build script, `crates/torchsnap-app/build.rs`,
tells Cargo which files git changes when the checked-out commit changes.
This holds for release and debug builds, as the tests that talk to a
running app read the hash to know which binary answers.

**The gadgets.** `gadgets/bundled.toml` lists the gadgets that ship with the
app. `just stage-bundled-gadgets` collects their archives in a folder, from
which the bundle takes them. It removes everything else from that folder, so
a gadget that is taken off the list is not in the next bundle.

## Consequences

- A bundle build in which only gadgets changed does not compile the app.
- Every commit compiles the app again, also one that changes only
  documentation, as the binary contains the new hash.
- A release build on macOS can still compile everything again, as the system
  sometimes empties the folder it compiles into (ADR 58).
