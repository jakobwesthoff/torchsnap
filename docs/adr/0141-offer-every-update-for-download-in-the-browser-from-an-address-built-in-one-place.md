# 141. Offer every update for download in the browser, from an address built in one place

Date: 2027-01-01

## Status

Accepted

Amends [25. Deliver updates through a signed feed on torchsnap.app, with an own client that installs by the atomic swap on macOS and links the release page on Linux](0025-deliver-updates-through-a-signed-feed-on-torchsnap-app-with-an-own-client-that-installs-by-the-atomic-swap-on-macos-and-links-the-release-page-on-linux.md): the window offers the download beside the install and after a failed one, the address is the release file of the running install for the offered version, on both systems, and the architecture of `UpdateTarget` is an enum.

## Context

The update window (ADR 25) offered a download only for a copy that cannot
update itself. On macOS the address was the latest disk image, on Linux the
release page of the offered version, where the user had to pick among the
files of two architectures and two formats.

## Decision

**A button that opens the browser on the file.** It reads "Download in
Browser" and the window stays open after it.

- An offer that can install has it in a second, quieter orange beside
  "Install and Restart", which stays the primary button.
- An offer that cannot install has it as its primary button.
- A failed download, signature check, unpacking or install has it between
  "Close" and "Try Again". A failed check for updates and an install that did
  not restart keep their buttons.
- "Skip This Version" and "Later" stand at the left of every offer.

The window is 640 points wide, and its smallest width holds the widest row of
buttons.

**One file builds the address.** `release_file.rs` of `torchsnap-updates`
knows which release file belongs to the running install and where it is for a
version, apart from the window, the feed and the engine, so a change of the
source touches one place:
`https://github.com/jakobwesthoff/torchsnap/releases/download/v<version>/<file>`,
with `Torchsnap.dmg`, `Torchsnap-<arch>.AppImage` or
`Torchsnap-<arch>.tar.gz`. On macOS it names the offered version.

**AppImage or tarball.** The AppImage runtime sets `APPDIR` to where it
mounted the image. The install is the AppImage when the running executable
lies below `APPDIR`. The variable alone proves nothing, as a program started
from another AppImage inherits it. Every other Linux install counts as the
tarball.

**Two architectures.** `Architecture` is an enum of `aarch64` and `x86_64`,
the two that releases are published for. The updater does not compile for
another one.

## Consequences

- A copy built from the sources on Linux is offered the tarball.
- Torchsnap cannot be built for a third architecture until the updater has an
  answer for it.
- A renamed release file needs the same change in `release_file.rs`, and
  installed versions keep asking for the old name.
