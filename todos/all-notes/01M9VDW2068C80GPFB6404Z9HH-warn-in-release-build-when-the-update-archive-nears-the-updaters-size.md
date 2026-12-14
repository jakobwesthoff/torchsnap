---
title: "Warn in release-build when the update archive nears the updater's size cap"
kind: improvement
component: project
origin: discussion
tags: [tooling]
---
# Warn in release-build when the update archive nears the updater's size cap

The updater refuses an update archive above 512 MiB (`MAX_UPDATE_ARCHIVE_BYTES` in `crates/torchsnap-updates/src/engine.rs`) and an app that unpacks to more than 2 GiB (`MAX_UNPACKED_BYTES` in `crates/torchsnap-updates/src/extract.rs`). An installed app keeps the caps it was built with, so a raise only helps the releases built after it. If an archive ever grew past the cap of an installed release, that release could no longer update. `just release-build` should warn early, while there is time to ship a raised cap first.

## Numbers

- The cap came with the update engine on 2026-12-05 (commit 0c84471c7, then named `ARCHIVE_LIMIT`). The only reason recorded is the comment "The 0.16.0 archive is 57 MiB", about a ninth of the cap.
- The 0.17.0 archive on GitHub is 71 439 727 bytes (68 MiB).

## Proposal

In `release-build` in `just/release.just`, after it copies `Torchsnap.app.tar.gz` into the release directory, print a warning when the archive is larger than half the cap, 256 MiB. A warning, not a failure: the release is still installable, the warning says a raised cap has to ship before the archive reaches 512 MiB. Whether the unpacked size gets the same check against 2 GiB is part of the work.

## Decisions

- Jakob, asqr 2026-12-15: file this todo for a warning in `release-build`.
