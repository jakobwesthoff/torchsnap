# 79. Release the Linux files for aarch64 next to x86_64

Date: 2026-12-27

## Status

Accepted

Amends [25. Deliver updates through a signed feed on torchsnap.app, with an own client that installs by the atomic swap on macOS and links the release page on Linux](0025-deliver-updates-through-a-signed-feed-on-torchsnap-app-with-an-own-client-that-installs-by-the-atomic-swap-on-macos-and-links-the-release-page-on-linux.md)

Amends [70. Release Linux as an AppImage and a tarball built in a Debian 12 container and published with the Mac release](0070-release-linux-as-an-appimage-and-a-tarball-built-in-a-debian-12-container-and-published-with-the-mac-release.md)

## Context

ADR 70 releases Linux for x86_64 only, and ADR 25 names one Linux entry of
the update feed. Torchsnap shall also run on a Raspberry Pi. A test on a
Raspberry Pi 5 with Debian 13 and GNOME on Wayland worked, from the tarball
and from the AppImage.

## Decision

**Two files for each of two architectures.** Every release carries
`Torchsnap-<arch>.AppImage` with its `.sig` and `Torchsnap-<arch>.tar.gz` for
`x86_64` and `aarch64`. The tarball unpacks into
`Torchsnap-<version>-<arch>/`. The hardware meant by `aarch64` is the
Raspberry Pi 4 and 5. Like Linux as a whole, it is in beta.

**One container per architecture.** `tools/linux-container --arch` runs the
container of ADR 70 as `linux/amd64` or `linux/arm64`. Each architecture has
an image and a target volume of its own. appimagetool and the type2-runtime
are pinned by SHA-256 per architecture. `tools/verify-bundle --arch` checks
that every ELF file of a bundle is built for the architecture it is for.

**One release.** `just release-build-linux` builds and signs the files of both
architectures. The feed gets the entries `linux-x86_64` and `linux-aarch64`,
each with the AppImage and its signature. `linux.json` and the feed's
`linux_sha256` list the SHA-256 of each AppImage and tarball by file name.
The client needs no change, as it reads the key `linux-<arch>` already.

## Consequences

- A release carries ten files instead of seven.
- A build that fails for one architecture stops the whole release.
- An Apple silicon Mac runs the aarch64 container natively and the x86_64 one
  emulated. An x86_64 host cannot make the aarch64 AppImage, as its
  appimagetool does not start under qemu.
- The desktop of Raspberry Pi OS, labwc, was tried in an emulated container
  only.
- CI builds and tests Linux on x86_64 only.
