---
title: "Add a notification host API for WASM gadgets"
kind: feature
component: gadget-host
horizon: someday
origin: discussion
tags: [api-design, macos]
---
# Add a notification host API for WASM gadgets

A WIT import that lets a WASM gadget post a desktop notification. It is deferred from the native keep-awake work (`docs/research/native-keep-awake.md`, section 9), which ships without an end-of-session notice. The user decided on 2026-10-03 that this API is evaluated separately, so it is parked on purpose.

## Use case

The awake gadget starts timed keep-awake sessions ("awake 30m"). Once
Torchsnap owns the timer, a session can end while the user is away from
the launcher, and nothing tells them it ended. Vorssaint, one of the
keep-awake tools the research looked at, posts a notification when a
session ends by timer or by its battery limit, and none on a manual
stop or quit.

## What the gadget runtime offers today

Checked on 2026-11-20, the async step of the
GPUI rewrite's gadget plan:

- The world `gadget` (`gadgets/gadget-sdk/wit/torchsnap-gadget.wit`,
  checked again 2026-12-31) imports `logging`, `blobs`, `image-types`,
  `requests`, `images`, `clipboard-types`, `clipboard`, `clipboard-watch`,
  `sql-storage`, `frecency`, `settings`, `opener`, `http`, `filesystem`,
  `assets`, `command`, `platform`, `path-resolver`, `website-metadata`,
  `app-commands`, `system-actions`, `dark-mode` and `launchables`, all from
  the `torchsnap:host` package
  (`gadgets/gadget-sdk/wit/deps/host/host.wit`), plus the interfaces of the
  gadget package itself (`tree`, `ui-types`, `catalog`, `ui-host`). None is
  a notification interface; `ui-host` has a `notify` function, which only
  queues a message for the gadget's own sessions.
- No `Cargo.toml` of the four host crates has a notification dependency.
- Gadget code runs when the host calls one of its exports. Since R3 that
  includes `gadget-events.update`, which the host also calls when a
  request the gadget started finishes or a timer it subscribed to fires
  (ADR 0044). A gadget can wait in a task with
  `time::sleep(duration)` (`gadgets/gadget-sdk/src/time.rs`) or keep a
  `Sub::every` timer, and its code runs again when that ends. WASM
  gadgets still cannot push to the frontend on their own (the `messaging` interface is gone, ADR 0047).

## The timing problem

Discussed with the user on 2026-10-03, before R3. A `notification`
import by itself is no problem, since a gadget calling a host function
is not a push in the sense of the removed `messaging` interface (ADR 0047). The difficulty for the awake use
case was when to call it: the session deadline fires while none of the
gadget's exports is running.

Three ways were discussed then:

- **(a) Timer poll.** A `Sub::every` timer of one minute whose message
  checks the lock's `is-held` and calls `notify` when a session it started
  has ended. Up to 60 s late; a tick due while the Mac sleeps is not made
  up, the timer runs at the first slot after the wake. Since 2026-12-03
  the default `Sub::every` ticks on a wall-clock slot of the gadget, so
  the lateness is still up to one interval; `.exactly()` counts the
  interval from the start of the timer instead.
- **(b) Host-side notice.** The gadget passes the notice text when it
  acquires the wake lock, and the host's power service posts it when the
  deadline fires. On time, but it couples the power service to
  notifications.
- **(c) Expiry export.** A new guest export such as `on-lock-expired`.

R3 adds a fourth that makes (a) and (c) unnecessary: the gadget starts a
task that sleeps until the session deadline (or a timer), and its
`update` then checks the lock and calls `notify`. Whether a sleep that
spans a system sleep ends on time is not checked. Preferred route now: a
general `notification` import plus a task or timer. Not decided beyond
that.

## Open points

- Permission: a manifest flag gated like the other interfaces, and the
  macOS notification authorization prompt for Torchsnap itself. Vorssaint
  lists the Notifications permission for its end-of-timer note.
- Shape of the call: title and body at least; whether a gadget icon,
  sound or click action belongs in it.
- A new WIT interface needs an ADR (ADR 0019). Since ADR 0026 it would
  go into the `torchsnap:host` package, and the interface gate
  (`crates/torchsnap-gadget-runtime/src/interface_gate.rs`) needs its
  permission rule.

## Decisions

- 2026-10-03, user: the native keep-awake work ships without an end-of-session notice, and this API is evaluated separately.

A failed gadget enable shows in Settings (ADR 0012) but raises no toast or notification. That would be host UI, not a gadget API, but it would share the host side with this API.

## Revisit when

No trigger known; reconsider at the next sweep.
