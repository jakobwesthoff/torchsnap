# 212. Offer every update for download in the browser, from an address built in one place

Date: 2027-01-01

## Status

Accepted

## Context

When there is a new version, Torchsnap shows the update window. On macOS it
can install the update from there itself. Some copies can't do this: no copy
on Linux can, and on a Mac it depends on where the app lies (ADR 61). Their
users have to download the new version and install it by hand.

Which file they need is not obvious. A release has a DMG for macOS, and for
Linux an AppImage and a tarball for each of two processors (ADR 160). On the
page of the release the user would have to know the right one.

## Decision

**Every offer of an update has the button "Download in Browser".** It opens
the browser on the one file that fits the installed copy, in the offered
version. The update window stays open.

- When Torchsnap can install the update, the button stands beside "Install
  and Restart", which remains the main button.
- When it can't, the download is the main button.
- When the download, a check or the installation has failed, the button
  stands beside "Try Again". It is missing after a failed search for
  updates, as there is no version to download then. It is also missing when
  only the restart failed, as the new version is already installed.

**One file builds the address, `release_file.rs` in `torchsnap-updates`.**
It knows which file of a release belongs to the running copy and where
releases lie on GitHub. Neither the window nor the rest of the updater knows
this. So when the downloads move, one place changes.

**On Linux, Torchsnap has to find out how it was installed.** An AppImage is
a single file that is mounted as a folder while it runs, and it puts the
path of this folder into the variable `APPDIR`. Torchsnap counts as an
AppImage when its own program lies in that folder. The variable alone proves
nothing, as a program that is started from another AppImage inherits it.
Every other copy counts as installed from the tarball.

**Only the two processors that we release for are known,** `aarch64` and
`x86_64`. The updater does not compile for another one, as there would be no
file to offer.

## Consequences

- Somebody who built Torchsnap on Linux from the sources is offered the
  tarball.
- Torchsnap can't be built for a third processor until the updater has an
  answer for it.
- Whoever renames a file of the release changes `release_file.rs` too.
  Installed versions keep asking for the old name, and their download button
  then leads nowhere.
