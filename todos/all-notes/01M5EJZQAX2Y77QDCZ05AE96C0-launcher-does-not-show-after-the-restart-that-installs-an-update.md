---
title: "Launcher does not show after the restart that installs an update"
kind: bug
component: backend
status: needs-discussion
origin: incident
tags: [macos]
---
# Launcher does not show after the restart that installs an update

After an in-app update, Torchsnap restarts into the new version and is meant to show the launcher once as a sign it is back. In-app updates from 0.12.0 on work (confirmed on 2026-10-21), but the launcher did not appear after that restart. That was before the GPUI rewrite. Observed in use, not reproduced or diagnosed. The GPUI app takes the marker differently, and whether its launcher stays visible after a real restart is unverified.

## How it is meant to work in the GPUI app

- The update state machine writes the marker file into the app data directory (`marker::write` in `crates/torchsnap-updates/src/state.rs`, file logic and tests in `marker.rs`) after the install and before the relaunch.
- At start step 20 (`crates/torchsnap-app/src/app/start.rs`), `update::take_marker` in `crates/torchsnap-app/src/app/update/updater.rs` consumes the marker and shows the launcher through the registry's launcher control. Tests cover the marker consumption and the show.

## Leads to check, none verified

- The marker never reaches the new start: a write failure only goes to the log (`log::warn!`), or the new process looks in a different data directory.
- The show happens but is undone at once: the app is not frontmost right after the relaunch, so the launcher gets a focus loss, and focus loss hides the launcher (`crates/torchsnap-app/src/windows/launcher/view.rs`, "Focus loss hides the launcher").

## Suggested next step

Run the two-hop rehearsal against the local feed (`tools/update-rehearsal`, with `TORCHSNAP_UPDATE_FEED` and `open --env`, as `docs/development.md`, "Environment variables", describes) and log the marker write and take, the show and any dismiss with its source, then decide the fix.
