---
title: "Let the user clear the launcher notice of a crashed gadget without turning it on"
kind: feature
component: ui
status: needs-discussion
origin: request
tags: [ux]
---
# Let the user clear the launcher notice of a crashed gadget without turning it on

When a gadget crashes, the launcher shows "<gadget> crashed and was turned off" under the search field. The notice stays until the gadget is turned on again or the app restarts (ADR 12). A user who wants the gadget to stay off has no way to make the notice go away. Requested on 2026-12-15.

## Current behaviour

- The host keeps the crash per gadget in memory. Turning the gadget on clears it (`crates/torchsnap-gadget-host/src/lifecycle.rs`, `crashes.clear` in the enable path).
- `GadgetsModel::crashed_gadgets` (`crates/torchsnap-app/src/models/gadgets.rs`) lists the crashes. The launcher builds its notice from them together with failed starts and load failures (`crates/torchsnap-app/src/windows/launcher/mod.rs`, `ProblemKind::Crash`), and shows one line, or a count when several gadgets have a problem.
- Settings show the cause beside the gadget's off switch for as long as the crash is kept.

## Open questions

- How the user clears it: a click or key on the notice, a launcher command, or both.
- Whether clearing hides only the launcher notice or also the cause in Settings.
- Whether the failed-start and load notices, which share the line, can be cleared the same way.

## Relations

- Relates to: [Keep what is wrong with a gadget in one status record instead of four stores](01M8MJPCFXNRKS3M85B8YX2A81-keep-what-is-wrong-with-a-gadget-in-one-status-record-instead-of-four.md)
