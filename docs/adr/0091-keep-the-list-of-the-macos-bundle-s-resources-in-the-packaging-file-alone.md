# 91. Keep the list of the macOS bundle's resources in the packaging file alone

Date: 2026-12-27

## Status

Accepted

Amends [14. Embed the fonts and the Heroicons, resolve shipped files by name and let gadgets name icons the host resolves](0014-embed-the-fonts-and-the-heroicons-resolve-shipped-files-by-name-and-let-gadgets-name-icons-the-host-resolves.md)

Amends [42. Ship the Rust crates' licence texts with cargo-about](0042-ship-the-rust-crates-licence-texts-with-cargo-about.md)

Amends [65. Find the resources of a Linux install in share/torchsnap next to bin, ship the emoji font there and branch for macOS and Linux only](0065-find-the-resources-of-a-linux-install-in-share-torchsnap-next-to-bin-ship-the-emoji-font-there-and-branch-for-macos-and-linux-only.md)

## Context

`REQUIRED_RESOURCES` in the platform crate repeated
`packaging/macos/required-resources.txt` line by line, and only tests used
it. ADR 14 has a test compare the two, ADR 42 has both list the licence
file, and ADR 65 keeps the constant as the list of the macOS bundle. The
list of a Linux package is the packaging file alone, and a test reads it.

## Decision

`packaging/macos/required-resources.txt` is the list of the macOS bundle.
The constant goes, and a unit test checks every name of
`ResourceName::ALL` against the file.

## Consequences

A runtime file the code looks up needs one list entry less.

No unit test compares the whole list any more. The tool tests still ask
for the licence texts of the fonts and the Heroicons and for
`THIRD-PARTY-NOTICES`. A removed line for one of the three icon files or
for `licenses/Rust-crates.txt` goes unnoticed, and `tools/verify-bundle`
checks only what the file lists.
