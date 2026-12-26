---
title: "Remove the target monitor from the control status, which is always null"
kind: refactor
component: backend
status: needs-discussion
impact: low
origin: review
tags: [cleanup, api-design]
---
# Remove the target monitor from the control status, which is always null

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code, not tried.

## Changes a decision

ADR 0032 (control protocol): "the launcher methods keep their names and reply shapes". Removing `target_monitor` changes the reply shape of `status`. The field reported a placement of the Tauri build; since the GPUI rewrite it carries no information. The amending ADR would say that `status` no longer has `target_monitor`.

`StatusReport::target_monitor: Option<TargetMonitor>` (`crates/torchsnap-control/src/host.rs`) is `None` at both production sites (`windows/launcher/session.rs`, `adapters/control_host.rs`). `TargetMonitor` still documents GTK model strings, although no window is GTK, and `status_carries_the_target_monitor` tests a value the app cannot build. torchsnap-docs `control-api/commands.mdx` says "Always `null` in this build".

## To decide

1. Remove the struct and the field. About 45 lines go. A script that reads `.result.target_monitor` with `jq` still gets `null` for a missing key; one that checks for the key breaks.
2. Remove the struct and keep a `null` on the wire (`target_monitor: ()`). No protocol change, one odd field stays.
3. Leave it for a later placement feature.

Recommendation: 1. Torchsnap is before 1.0 and a key that never had a value here helps nobody.

Also to update with option 1: `crates/torchsnap-app/tests/control.rs` (the key list), `torchsnap-gadget-host/examples/headless.rs`, the tests that set the field, `CHANGELOG.md` under `Removed`, and in torchsnap-docs (`next` branch) `control-api/commands.mdx`, `control-api/index.mdx` and `style-reference.mdx`.

Effort: small.
