---
title: "Show in the developer console which events a gadget took"
kind: improvement
component: gadget-host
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

## Decided (Jakob, asqr round 134, 2026-12-01)

- Per event: its kind and its identifying part (action command, settings action message, setting key, shortcut, schedule and timer id, request id), for example `events=completed #12, tick refresh, setting manual_token`.
- Where: as a field of the existing `gadget.update` record (`crates/torchsnap-gadget-runtime/src/runtime/instance.rs`, around lines 730-760), not a record per event.
- A `Completed` event names the start of its request (the operation number) when that number is at hand cheaply.
- Redaction, Jakob's note: "da muss nichts geschwärzt werden es ist ne entwicklerkonsole. wenn man das nicht haben will schaltet man sie ab und auch im log muss nichts geschwärzt werden wenn man es nicht will schaltet man es ab". The action command is shown as written. Settled in round 138: the URL redaction that the console and the log file apply to every text today (ADR 0087, `redact_urls` in `crates/torchsnap-console/src/file_text.rs`: drops userinfo, query and fragment) goes entirely, in the console and in the log; escaping control characters and the length caps stay. A changed setting's value is shown with its key (`setting manual_token=…`). The log file cannot be switched off yet: todo "Let the user turn the log file off".

## Decisions

- Jakob, 2026-12-01 (chat): create a todo and queue it for discussion.
- 2026-12-01, Jakob, asqr round 134: kind plus identifying part as a field of `gadget.update`, link a completion to its start, nothing redacted in the developer console (details in round 138).
- 2026-12-01, Jakob, asqr round 138: URL redaction gone entirely (console and log, ADR 0087 amended), setting values shown.
