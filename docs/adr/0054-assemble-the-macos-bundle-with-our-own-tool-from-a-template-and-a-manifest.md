# 54. Assemble the macOS bundle with our own tool from a template and a manifest

Date: 2026-09-22

## Status

Accepted

## Context

An app on macOS is a folder with a fixed layout, called a bundle. In
`Torchsnap.app` lie the program itself, the files it needs while it runs,
such as the gadgets and the mascot pictures, and the `Info.plist`. This is a
file in which macOS reads the app's name, version, icon and the file types
it opens.

Cargo builds only the program. Something has to put the bundle together.
There are ready-made tools for this, and two of them came into question:

- cargo-bundle signs only with a certificate from a `.p12` file, and it does
  not notarize (ADR 53).
- cargo-packager can't set the icon of Torchsnap's own file type,
  `.torchsnap`, and can't ship the app icon as an asset catalog (ADR 71). It
  also lays out the DMG by scripting Finder (ADR 55).

## Decision

**Torchsnap assembles its bundle with a tool of its own,
`tools/bundle-app`.** It takes a version and the built programs, Torchsnap
and its helper programs (ADR 146), and writes `Torchsnap.app`. Two files in
`packaging/macos/` say what else goes in:

- `Info.plist.in` is the template of the `Info.plist`. The tool fills in the
  version and the oldest macOS the app runs on (ADR 57).
- `resources.manifest` lists the files that the app needs while it runs, one
  line for each source with its place in the bundle.

The tool does not sign. That is a later step, so that a build for
development can stay unsigned (ADR 53). It builds the bundle beside its
final place and renames it at the end, so a failed run leaves no half-built
bundle.

**The version comes from one place,** the version of the crate
`torchsnap-app`.

**Every bundle is checked after it is built.** `tools/verify-bundle` looks
at the finished bundle: whether the `Info.plist` is right, the programs are
built for Apple silicon and every file that the app looks up is there.
`just fullcycle` does this with a debug build, so a broken template or a
missing file shows up long before a release.

## Consequences

- Nothing adds a key to the `Info.plist` by itself. A key that macOS needs
  has to be written into the template.
- A new file that the app needs while it runs gets a line in
  `resources.manifest`, or it is not in the bundle. When the code looks the
  file up, it also gets a line in `required-resources.txt`. Without that
  line, nobody notices when it is missing.
- The Linux release is put together by the same tool, but from lists of its
  own, `resources.manifest` and `required-files.txt` in `packaging/linux/`.
  A file that both systems need has to be in the lists of both.
