# 86. Notify Linux users of updates with a link to the release page and check from the launcher

Date: 2026-12-11

## Status

Accepted

Amends [25. Deliver updates through a signed feed on torchsnap.app, with an own client that installs by the atomic swap](0025-deliver-updates-through-a-signed-feed-on-torchsnap-app-with-an-own-client-that-installs-by-the-atomic-swap.md)

Amended by [90. Release Linux as an AppImage and a tarball built in a Debian 12 container and published with the Mac release](0090-release-linux-as-an-appimage-and-a-tarball-built-in-a-debian-12-container-and-published-with-the-mac-release.md)

## Context

ADR 25 describes an update client for macOS: it reads the feed's
`darwin-<arch>-app` or `darwin-<arch>` entry, honours `min_macos`,
installs by the atomic swap, and treats a newer feed without such an
entry as an error. On Linux every check against a feed written for
macOS failed with that error, the client logged a warning about the
unknown macOS version at every check, and the update window's only link
was the latest DMG.

Linux has no tray in the first release. On macOS only the tray reminds
of an update after "Later".

## Decision

**Lockstep releases.** macOS and Linux release every version for both
systems. The feed gets a signed `linux-x86_64` entry (the AppImage of
the version and its minisign signature with the update key). Writing that
entry belongs to the Linux release work (ADR 90),
not to the client.

**`UpdateTarget`.** One value in `torchsnap-updates` says what the client
differs in per system, built once by `UpdateTarget::current()`:
`Mac { arch }` on macOS and `Linux { arch }` on every other system, with
`arch` from `std::env::consts::ARCH`. The feed, the engine and the state
machine ask it instead of testing the system themselves. `FeedBackend`
holds it in place of the architecture.

- `Mac` keeps the keys `darwin-<arch>-app` and `darwin-<arch>`, the
  `min_macos` check, the error for a missing entry and the latest-DMG
  download link.
- `Linux` reads the key `linux-<arch>` and ignores `min_macos`. A feed
  without a `linux-<arch>` entry, which a macOS-only release is, is
  `Decision::UpToDate` on Linux, not an error. A dynamic feed serves one
  entry for every key.

**No self-install on Linux.** For a target that installs nothing,
`FeedBackend::check` sets `LocationProblem::NoInstaller` without asking
the bundle swap. The update window offers Download for any location
problem. The sentence of `NoInstaller` is "The Linux version of Torchsnap
can't update itself yet. Download the new version from its release page
and install it the way you installed this one."

**The Download link.** `Offer` carries `download_url`, which the backend
takes from `UpdateTarget::download_url`, and the state machine copies it
into the available state. The `DOWNLOAD_URL` constant is gone. On macOS
it is the latest DMG, `https://github.com/jakobwesthoff/torchsnap/releases/latest/download/Torchsnap.dmg`.
On Linux it is the release page of the offered version,
`https://github.com/jakobwesthoff/torchsnap/releases/tag/v<version>`.

**The macOS version.** `check_context` reads the macOS version only for
the `Mac` target. Linux logs no warning about it.

**A launcher command on every system.** The launcher lists "Check for
Updates" next to "Settings" and "Quit Torchsnap". `Command::CheckForUpdates`
of the built-in commands gadget has the subtitle "Look for a new version
of Torchsnap", the icon `arrow-path`, the keywords `update`, `upgrade` and
`new version`, and the primary action "Check". It returns
`HostEffect::CheckForUpdates`, which the host hands to
`HostServices::check_for_updates`. The app's adapter posts
`crate::update::check_for_updates`, the function the tray item calls, to
the main thread.

**What changes in ADR 25.** The error for a newer feed without a platform
entry applies to the `Mac` target only. The feed keys, the client's
`min_macos` handling and the download link depend on the target. The
swap is the only install on macOS, and Linux installs nothing.

## Consequences

- On macOS the feed keys, the `min_macos` handling, the download link and
  the location problems are the ones of ADR 25.
- The launcher entry "Check for Updates" also appears on macOS.
