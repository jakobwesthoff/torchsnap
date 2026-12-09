---
title: "Evaluate automatic safeguards for keep-awake sessions"
kind: investigation
component: gadgets
status: needs-discussion
horizon: someday
origin: discussion
tags: [api-design, macos]
---

# Evaluate automatic safeguards for keep-awake sessions

The native keep-awake (`docs/research/native-keep-awake.md`) ships with
no safeguards: a session runs until the user stops it, its timer ends,
Torchsnap quits or the gadget is disabled. This was raised in the
discussion that settled the design on 2026-10-03, and the user asked for
this todo to evaluate the candidates below as later extensions of the
gadget, including new host interfaces such as a battery one.

## Decisions

- 2026-10-03, user: native keep-awake ships with no safeguards. The
  candidates below are later extensions to evaluate.

## Candidates

- **Pause while the screen is locked.** Vorssaint listens for the
  `com.apple.screenIsLocked` and `com.apple.screenIsUnlocked`
  distributed notifications, releases its assertions and stops its
  jiggle while locked, and on unlock re-applies them or ends the session
  if its timer ran out meanwhile.
- **Battery limit.** Vorssaint ends a session on battery power at or
  below a limit (0, 5, 10, 15 or 20 %, default 10), checked every 30 s,
  and does not start automatic sessions below it.
- **Stop in Low Power Mode.** KeepingYouAwake has a
  `KYALowPowerModeMonitor` package next to its `KYABatteryMonitor` for
  deactivating on these conditions.

The research doc's section 6 lists the wider set of automatic start and
stop conditions as compartment C10 (external display, running apps,
power source, fullscreen, media). They belong to the same evaluation.

## Constraints from the gadget runtime

Checked after step R3 of the gadget API plan, on 2026-11-20:

- A WASM gadget runs only when the host calls one of its exports. Since R3 the host also calls `gadget-events.update` for the gadget's subscriptions: `every(timer)` fires a gadget-scope timer (at most 16 per gadget), and a host event source is added as an `extension` subscription kind without breaking the WIT (`subscription` in `gadgets/gadget-sdk/wit/torchsnap-gadget.wit`; section 15 of the gadget UI architecture document attached to the todo "Finish the declarative gadget API and gadget UI rebuild" names such host event sources as additive kinds). A screen lock or power-source event can therefore reach the gadget as a new subscription kind instead of being polled.
- Polling stays possible with a `Sub::every` timer and a new host query (battery level, power source, screen lock state). The timer runs while no view is open and the launcher is hidden, and its interval is not bound to the one-minute minimum of the cron schedules ADR 0016 introduced, which are gone from the manifest. Since 2026-12-03 `Sub::every` ticks on wall-clock slots by default (`k * interval + offset`, the offset a hash of the gadget id and the timer key); a poll that must run one interval from its start asks for `.exactly()`. A Mac that slept runs the work at the first slot after it woke, and the ticks missed during the sleep are not made up (`crates/torchsnap-base/src/recurring.rs`).
- The alternative is host-side policy: the gadget passes conditions when it acquires the wake lock, and the host's power service watches them and releases the lock.
- A new privileged host service goes into `torchsnap:host`, gated by a manifest permission shown in the install review (decision Q35 of the gadget API plan).

## Questions to answer

- Which safeguards are worth having, and which default on.
- A host event source as a subscription kind, gadget polling through new
  query interfaces (`battery`, power source, screen lock state) on an
  `every` timer, or conditions enforced by the power service.
- How a session ended by a safeguard is reported. This ties into the
  notification host API todo, see Relations; R3's `report-problem`
  effect only shows text on the gadget's Settings card.

## Revisit when

No trigger known; reconsider at the next sweep.

## Relations

- Relates to: [Add a notification host API for WASM gadgets](01M414X1HQ141VAAEC7AJ0Y7X6-add-a-notification-host-api-for-wasm-gadgets.md), for how a session ended by a safeguard is reported
