# 95. Return a handle from a port call that opens something with a lifetime

Date: 2026-12-27

## Status

Accepted

Amends [39. Cross threads through a main-thread queue, reach core through one port per model and run blocking calls on core's pools](0039-cross-threads-through-a-main-thread-queue-reach-core-through-one-port-per-model-and-run-blocking-calls-on-core-s-pools.md)

## Context

ADR 39 says that each model reaches core through one port trait that
takes and returns plain data.

A view session is used by two models, the launcher and the settings
page. To keep to plain data, the session calls were declared twice, on
`LauncherPort` and on `GadgetsPort`, and each took the gadget and session
id as an argument.

A view session has a lifetime and calls of its own. `LauncherPort`
already returns one such object, `SearchHandle`, whose drop cancels the
search.

## Decision

A port call that opens something with a lifetime returns a handle:
`SearchHandle` for a search, `ViewHandle` for a view session. The
handle's methods address what was opened, and dropping it ends it.
`LauncherPort` and `GadgetsPort` return the same `ViewHandle`, which
`adapters/` implements once over the gadget host and `test_support/`
fakes once. Every other port call takes and returns plain data.

A view's messages still go to the sink given to the open.

## Consequences

A session call exists once on the app's side. A fake port that opens
views hands out a fake handle.

A window closes a session by dropping its handle. The launcher drops the
old view before it opens the next one, as the host refuses a second view
of the same gadget in the launcher.

A handle that outlives its session, also across a gadget that was turned
off and on again, closes nothing: the host never mints a session id of a
gadget twice.
