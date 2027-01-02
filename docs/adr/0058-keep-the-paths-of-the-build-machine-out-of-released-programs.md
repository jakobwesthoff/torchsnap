# 58. Keep the paths of the build machine out of released programs

Date: 2026-09-22

## Status

Accepted

## Context

A compiler writes paths into the program it builds, for example the path of
a source file. On the machine where a release is built, these paths lie
below the home directory of the maintainer. So this directory would be in
every download if nothing was done about it.

## Decision

**A released program contains no path of the home directory or of the
checkout it was built from.** This holds for macOS and for Linux. The
recipe `just bundle`, which builds the programs for a release, tells the
Rust compiler to replace both paths with neutral ones. The gadgets that
ship with Torchsnap are built with the same setting.

**On macOS the release is also built outside the home directory.** The
compiler for the graphics code and some build scripts write the path of
their working folder into the program, and the setting for the Rust compiler
does not cover them. So the build uses a folder below `/private/tmp`. The
variable `TORCHSNAP_RELEASE_TARGET_DIR` names another one.

**The finished programs are searched for such paths.**
`tools/verify-bundle --check-paths` fails when it finds one in a program or
in a gadget that ships with it. A path that may stay would have to be listed
in `packaging/macos/path-allowlist.txt`.

## Consequences

- macOS empties `/private/tmp` from time to time. The next release build
  then compiles everything again.
- Any account of the Mac can write to `/private/tmp`. So the recipe refuses
  a build folder that another account created or can change, as somebody
  could exchange the program there before it is packed.
