# 52. Build and publish releases on the maintainer's Mac with one Apple silicon DMG

Date: 2026-09-22

## Status

Accepted

## Context

A release of Torchsnap for macOS is a disk image, a DMG, that people
download and open. To make one, somebody has to build the app, sign it, have
Apple check it and upload the result to GitHub.

Signing needs secrets: the certificate that names the developer, the access
to Apple's checking service and the key that signs updates. A build on
GitHub's servers would need all of them stored at GitHub. So it has to be
decided where a release is made, and for which Macs.

## Decision

**A release is built, signed and published on the maintainer's Mac.** No
certificate, password, key or token for a release is stored in GitHub.
GitHub Actions only runs the checks and tests of the repository, which need
no secrets.

**Building and publishing are two steps.** `just release-build <version>`
makes all files of the release and puts them into `target/release-dist`.
`just release-publish <version>` tags the commit and uploads the files. In
between, the maintainer can try the DMG before anything is public.

The second step publishes only what the first one made. The build records
its version, its commit and the checksum of the DMG in `release.json`. When
one of them no longer fits, `release-publish` refuses. The same two steps
carry the Linux files (ADR 160) and the files for updates (ADR 59).

**A release is built from a commit that is already on `origin/main`.** So
anyone can check out exactly what was shipped.

**Every release has one DMG, for Macs with Apple silicon.** There is no DMG
for Intel Macs and none that holds both builds. The file is always called
`Torchsnap.dmg`, without a version or a processor in its name. The download
button of torchsnap.app links to the file of that name in the latest
release, so its link works for every release.

## Consequences

- Only somebody who has the certificate and the keys on their own Mac can
  make a release. `docs/releasing.md` lists what is needed and walks through
  the steps.
- Nothing may be committed to `main` between the two steps. Otherwise the
  commit no longer fits and the release has to be built again.
- An Intel Mac can't run the released app.
- Renaming the DMG breaks the download button.
