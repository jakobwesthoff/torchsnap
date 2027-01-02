# 59. Deliver updates through a feed on torchsnap.app and a signed archive

Date: 2026-09-24

## Status

Accepted

## Context

An installed Torchsnap should find out by itself that there is a new
version. For this it needs a place to ask. It also has to be sure that what
it downloads really comes from us, as an update replaces the whole app.

Older releases are part of the question. Torchsnap 0.12 to 0.16 update
through a ready-made updater, `tauri-plugin-updater`, and will keep asking
for updates as long as somebody uses them. They expect a certain feed and a
certain archive, and we can't change them any more.

## Decision

**Torchsnap asks a feed, a JSON file at
`https://torchsnap.app/updates/latest.json`.** It names the newest version,
its release notes and, for each system, where its update is and the
signature of that file. For macOS this is an archive with the app, for Linux
the AppImage of each processor (ADR 160).

**The release writes the feed, and the website serves it.** Every release on
GitHub carries the feed as `release.json`. When the website is built, it
takes this file from the latest release. `just release-publish` starts that
build. If the download of the file fails, so does the build, and the old
site with its feed stays online. Betas don't count as the latest release, so
they are never offered.

The address of a file in the feed contains its version. An address of the
"latest" file would be wrong for a while after each release: GitHub would
already hand out the new archive, and the feed would still describe the old
one.

**The archive is signed, the feed is not.** The maintainer signs the archive
with a secret key, the updater key (ADR 56). Its public half,
`packaging/updater/pubkey.txt`, is built into every app. So somebody who
changes the feed or the archive still can't make an app install what we did
not sign. What the app checks in detail is in ADR 60.

**The same feed serves old and new releases.** The app reads it with a
client of its own, the crate `torchsnap-updates`. It uses the same feed, the
same key and the same archive as 0.12 to 0.16, so one release updates them
all.

**The feed can be replaced for a test.** The environment variable
`TORCHSNAP_UPDATE_FEED` names another address, in every build. The signature
is checked all the same.

## Consequences

- The fields that the old releases read must stay in the feed, and the
  archive must keep its form: `Torchsnap.app` as its only top folder. New
  fields can be added. `docs/releasing.md`, "The update archive and the
  feed", says which fields these are.
- The updater key must not get lost. Without it or its password, no
  installed app accepts another update, and every user has to install
  Torchsnap again by hand.
- An installed app learns of a release only after the website has been built
  again.
- Every check is a request to torchsnap.app. GitHub Pages serves this site
  and sees the IP address of the user.
