---
title: "A settings change can wait in Tauri until the next event"
kind: bug
component: backend
origin: upstream
tags: [concurrency, dependencies]
---
# A settings change can wait in Tauri until the next event

Settings changes reach the Rust side of the Tauri build as a Tauri event. In tauri 2.11.6, `emit_filter` has its own lost wakeup: a pending emit is flushed only by a holder whose event had a Rust handler, and the Retry thread and the shortcut reactor emit events that have none. A settings-changed emit can then wait until the next change. Found on 2026-10-21 in the review of the settings dispatcher fix, read in the tauri 2.11.6 source, not reproduced.

## Impact

Rare: a setting change or switch applies late, only once something else changes.

## Suggested fix

Send settings changes from the frontend to Rust through a command instead of an event, so delivery does not depend on Tauri's emit queue. Check the current tauri version first; the upstream behaviour may have changed.

## Update (2026-11-06)

Written against `tauri` 2.11.6. Torchsnap is on 2.12.5, whose `src/event/listener.rs` differs (`try_lock`, a replay guard). Whether this is still true has not been checked; re-read 2.12.5 first.

## Update (2026-11-15)

The other half of the original todo, a panicking listener stopping every settings reaction, is fixed in `torchsnap-core`: the dispatch thread catches each panic and logs it with the gadget's id. Only the Tauri event path is left here. The core path is not affected, since `tokio` broadcast wakes the dispatch thread directly. The GPUI build has no Tauri event, so this todo closes with the removal of the Tauri build.
