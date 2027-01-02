# 27. Resolve shipped files by name

Date: 2026-04-05

## Status

Accepted

## Context

Some files ship beside the Torchsnap binary and not in it, such as the set
of mascot pictures or the archives of the bundled gadgets. The app reads
them while it runs, so it has to find them.

Where they are depends on how the app was started. In the app bundle on
macOS they lie in `Contents/Resources`, and a Linux install has a folder of
its own for them (ADR 149). A developer who starts a debug build has neither
and wants to use the files in the checkout.

The path of the checkout must not get into a release. It would tell where
on the maintainer's computer the binary was built, and the check of a
finished release refuses such a path (ADR 58).

## Decision

Code asks for a shipped file by a name and never by a path. The names are
the variants of `ResourceName` in `torchsnap-platform`, such as `Mascots`
and `Gadgets`. Each name knows two paths: one inside an install and one in
the checkout.

The lookup tries these places in order and takes the first that has the
file:

1. the directory in the environment variable `TORCHSNAP_RESOURCE_DIR`, for
   a binary that runs outside an install;
2. the resource directory of the install that the binary lies in;
3. in debug builds only, the checkout. This is the one the crate was built
   from, or the one that `TORCHSNAP_REPO_ROOT` names.

A release build does not contain the third step, and so no path of a
checkout either.

**The packaging has the list of the files.** For the macOS bundle it is
`packaging/macos/required-resources.txt`, and for Linux
`packaging/linux/required-files.txt`. `tools/verify-bundle` checks that a
finished bundle has every file on its list. The code keeps no second list. A
unit test only checks that each `ResourceName` is on the lists of the
systems that ship it.

## Consequences

- A release starts without a checkout.
- A new file that the code looks up needs a `ResourceName` and a line in the
  packaging files of each system. `docs/development.md` has the steps under
  "Adding a runtime file".
- `tools/verify-bundle` only looks for what is on the list. A file that is
  missing both on the list and in the bundle goes unnoticed. Tests in
  `tools/tests/` make sure that the licence files stay on the macOS list,
  but not every other file has such a test.
