# 160. Release Linux as an AppImage and a tarball for x86_64 and aarch64 with the Mac release

Date: 2026-12-11

## Status

Accepted

## Context

Torchsnap runs on macOS and on Linux. A release for macOS is a DMG, built
and published on the maintainer's Mac (ADR 52). Linux has no such single
form. Its distributions have package formats of their own, and a program is
built for one kind of processor.

So it has to be decided which files a user of Linux gets, for which
processors, and how they come into the same release.

Linux does not only run on PCs. Torchsnap should also run on a Raspberry Pi,
which has an ARM processor. A test on a Raspberry Pi 5 with Debian 13 and
GNOME worked with both files that are described below.

## Decision

**Every release has two files for Linux, for each of two processors.** The
processors are `x86_64`, as in most PCs, and `aarch64`, which here means the
Raspberry Pi 4 and 5.

- `Torchsnap-<processor>.AppImage` is a single file that the user starts
  directly. It installs nothing on the system.
- `Torchsnap-<processor>.tar.gz` is an archive with a script, `install.sh`.
  The script copies Torchsnap into `~/.local` of the user, without root, and
  adds it to the applications menu. `uninstall.sh` removes it again and
  keeps the user's data. The folders inside are those of ADR 149.

Like the DMG, the files have no version in their name.

**Linux is released together with macOS, never on its own.** There is one
version, one release on GitHub and one update feed for both (ADR 59). The
AppImages are signed with the updater key, like the archive for macOS
(ADR 56), and the feed has an entry for each of them.

`just release-build` on the Mac makes the Linux files first, in a container
(ADR 161). They can also be built before on a Linux machine and copied to
the Mac. The Mac uses them only when they belong to the same version and
commit and their checksums are right. Otherwise it builds them itself.

## Consequences

- If the build fails for one processor, there is no release at all.
- An AppImage is mounted like a disk each time it starts, and that takes
  time. In a virtual machine with GNOME, the launcher was visible about
  195 ms after the shortcut with the AppImage, and after 93 ms with the
  tarball.
- On the desktop of Raspberry Pi OS, labwc, Torchsnap was only tried in an
  emulator.
- CI builds and tests Linux on `x86_64` only. A fault that only Linux on
  `aarch64` has does not show up there.
