---
title: "Show in the developer console which events a gadget took"
kind: improvement
component: gadget-host
status: needs-discussion
horizon: next
origin: request
tags: [logging, gpui-rewrite]
---
# Show in the developer console which events a gadget took

Jakob, 2026-12-01, looking at the developer console screenshots: the console shows records such as "bangs took 1 events" with the field `events=1`, but not which event it was or what it carried. Would it help a gadget author to see that? File it and queue it for discussion.

## Today (read 2026-12-01)

- The record is written by `update` in `crates/torchsnap-gadget-runtime/src/runtime/instance.rs` (~line 725 to 770): the operation `gadget.update` gets the field `events` (the count) and finishes at Debug with `"{gadget} took {n} events"`. The events themselves (`told`) are in hand there.
- The event kinds (`Event` in `crates/torchsnap-gadget-runtime/src/runtime/lane.rs`): `Action(command)` of a result's action, `SettingsAction(message)` of a settings page action item, `Setting { key, value }` when a setting of the gadget changed, `Shortcut(id)`, `Scheduled(id)`, `Completed(RequestId)` when a request the gadget started has finished, `Tick(id)` of a timer. Each `Queued` also carries the stamp of the user interaction behind it.
- The console redacts URLs, escapes control characters and cuts to a cap (`docs/development.md`, the console rules).

## To discuss

- What to show per event: the kind and its identifying part (action command, setting key, shortcut/schedule/timer id, request id) is cheap and says what woke the gadget. A setting's value can be a secret (the ZeroTier token is a setting), and an action command is the gadget's own string and may carry user input, so values need a rule: never, redacted, or only at Trace.
- Where: as fields of the existing `gadget.update` record (for example `events=completed #12, tick refresh`), or one Trace record per event, or both (summary at Debug, details at Trace).
- Whether a `Completed` event should name the request it ends (the operation number of the request's start), so the console can link the two.
- The docs page `development/devtools.mdx` of torchsnap-docs ("What Torchsnap writes about your gadget") gets the new fields.

## Decisions

- Jakob, 2026-12-01 (chat): create a todo and queue it for discussion.
