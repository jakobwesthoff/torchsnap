# 78. Find the resources of a Linux install in share/torchsnap next to bin, and branch for macOS and Linux only

Date: 2026-12-10

## Status

Accepted

Amends [14. Embed the fonts and the Heroicons, resolve shipped files by name and let gadgets name icons the host resolves](0014-embed-the-fonts-and-the-heroicons-resolve-shipped-files-by-name-and-let-gadgets-name-icons-the-host-resolves.md)

Amended by [83. Choose each Linux service's implementation from what the desktop session offers, once at start](0083-choose-each-linux-service-s-implementation-from-what-the-desktop-session-offers-once-at-start.md)

Amended by [85. Ship a renamed bitmap emoji font as a resource file of the Linux install](0085-ship-a-renamed-bitmap-emoji-font-as-a-resource-file-of-the-linux-install.md)

## Context

Under ADR 14 the macOS implementation of `Resources` finds the shipped
files in the directory `TORCHSNAP_RESOURCE_DIR` names, in
`Contents/Resources` of the bundle the binary sits in, and in debug
builds in the checkout. On Linux `Resources` was the `Unsupported` one,
which has no resource directory and no checkout fallback. A release
build found neither the bundled gadgets, the mascot pack nor the
acknowledgements, and a debug build found neither the mascot set nor
`THIRD-PARTY-NOTICES` in the checkout.

The first Linux release ships an AppImage and a tarball of one layout,
and distribution packages may follow. The compile helper is found next
to the executable (`Program::bundled`), on every system.

The app picks the platform implementation by target in one place,
`crates/torchsnap-app/src/platform.rs`. The library crates are also
checked for Windows in CI and by `just check-portable`; the app crate is
not.

## Decision

**The Linux layout.** A Linux install is a prefix with the executable and
the helper in `bin/` and the resource directory in `share/torchsnap/`,
for the AppImage, the tarball and later distribution packages. Both are
found relative to the executable, so the prefix can lie anywhere.
`share/torchsnap/` holds the files under the names they have in
`Contents/Resources` (`ResourceName::bundle_path`).

**One lookup for both systems.** `ResourceLookup` in
`crates/torchsnap-platform/src/resources.rs` is the `Resources` of macOS
and Linux. It looks in the order of ADR 14: the override, the resource
directory of the install, the debug checkout. An `InstallLayout` names
the directory the executable sits in and the resource directory below
its parent: `APP_BUNDLE` is `MacOS` with `Resources`, `UNIX_PREFIX` is
`bin` with `share/torchsnap`. Each system's `platform()` passes its
layout, which is the only part of the lookup that differs per system.
An executable in the layout's executable directory whose resource
directory is missing is a broken install: the lookup logs a warning that
names the expected path and has no other fallback.

**macOS and Linux only.** The app branches for exactly macOS
(`cfg(target_os = "macos")`) and Linux (`cfg(target_os = "linux")`) and
has no placeholder for other systems, since it is not compiled for them.
The library crates compile on every target CI checks, Windows included,
through `cfg(unix)` and `cfg(target_os = "linux")` gating and
`Platform::unsupported()`, without code written ahead for Windows.
Windows gets its own branch when it is supported.

## Consequences

- The macOS lookup keeps its order and its paths; its tests run on Linux
  as well, since `resources.rs` compiles on every target.
- A debug build on Linux finds the mascot set and `THIRD-PARTY-NOTICES`
  in the checkout, as on macOS.
- `TORCHSNAP_RESOURCE_DIR` names a directory laid out like
  `share/torchsnap` on Linux.
- The list of required files of a Linux package is part of the Linux
  packaging; `REQUIRED_RESOURCES` stays the list of the macOS bundle.
- Whether an AppImage in extract-and-run mode finds `share/torchsnap`
  has not been tried.
