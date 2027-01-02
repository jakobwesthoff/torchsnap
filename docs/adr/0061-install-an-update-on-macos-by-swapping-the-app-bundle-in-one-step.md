# 61. Install an update on macOS by swapping the app bundle in one step

Date: 2026-09-24

## Status

Accepted

## Context

On macOS an app is a folder, the bundle `Torchsnap.app`. To update itself,
Torchsnap has to replace this folder while it runs from it. The new version
has been downloaded, checked and unpacked before that (ADR 60).

Replacing a folder usually takes several steps: move the old one away, then
move the new one in. If the second step fails, the app is gone, and
somebody has to bring the old one back.

It also does not work everywhere. The user may have started Torchsnap from
the DMG without installing it, or another user of the Mac may have installed
it in a folder that this user can't write to.

## Decision

**On macOS the swap is the only way an update is installed.** The system can
exchange two folders in a single step, with the call
`renamex_np(RENAME_SWAP)`. Afterwards the new app is in the place of the old
one, and the old one is deleted. If the swap fails, the installed app is
exactly as it was. So there is no backup, and nothing to clean up in the
place where the app lies.

Two other ways were rejected:

- **Two moves with a backup, for disks that can't swap.** The disk a
  supported Mac starts from always has the file system APFS, which can.
- **An installation as administrator, after asking for the password.**
  Torchsnap would have to build a shell command out of paths and run it with
  all rights. It is also rarely needed, as every administrator of a Mac can
  write to `/Applications`.

**Where the swap can't work, Torchsnap offers a download in the browser
instead** (ADR 212). It finds this out before it downloads anything. These
are the cases, for example:

- Torchsnap runs from the mounted DMG or another read-only volume.
- macOS runs a copy of it from a temporary place, as it does with an app
  that was opened where it was downloaded. A swap would replace this copy
  and not the app that the user sees.
- The user may not change the app or its folder.
- The disk can't swap.

The update window says which case it is. When Torchsnap can't find out
whether a swap would work, it offers the update and tries.

**On Linux Torchsnap does not install updates yet.** It reads the same feed, tells the
user that there is a new version and offers the download. The user installs
it in the way they installed the old one.

## Consequences

- A user who can't write to the folder of the app replaces it in Finder.
  Finder asks for the administrator password itself.
- The new app has to be unpacked on the same disk as the old one, as a swap
  works only within one disk.
- A disk image that can be written to is not recognized as one. Torchsnap
  treats it like any other disk.
