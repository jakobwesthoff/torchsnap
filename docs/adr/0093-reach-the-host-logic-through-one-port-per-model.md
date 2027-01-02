# 93. Reach the host logic through one port per model

Date: 2026-11-17

## Status

Accepted

## Context

What a window shows comes from a model, the state behind the window. The
model for the page of gadgets, for example, knows which gadgets there are
and which one has failed. It gets this from the host logic, the part of
Torchsnap that runs the gadgets, looks for updates and keeps the settings.

The host logic hands out large objects, such as the `GadgetHost`, which
holds every gadget. A model built directly on one of them could not be
tested without starting the host logic.

## Decision

**Each model reaches the host logic through a trait of its own, its port.**
The trait has exactly the calls that this model needs, such as `GadgetsPort`
for the list of gadgets. A port takes and returns plain data. It names no
type of GPUI, the UI framework, so implementing one needs no running app. A
call that opens something lasting, such as a search, returns a handle
(ADR 174).

**`adapters/` implements the ports over the host logic.** It is the one
place in the app that works with its objects.

**A window goes through its model.** It may use neither `adapters/` nor
`bridge/`, where the crossing to the threads of the host logic is (ADR 91).
Otherwise it would have a second way to the host logic, past the port.

**A test hands the model a fake port** from `test_support/`, which answers
with what the test wants to see.

Two models have no port. The one behind the Frecency and Website Metadata
pages and the one of the welcome window hold objects of the host logic
themselves. Their tests use the real objects, for example over stores in a
temporary directory. Another model may do the same when it needs no fake,
with an `#[expect(clippy::disallowed_types)]` that gives this reason.

## Consequences

- A new model that needs something from the host logic brings three things:
  its port, the adapter and the fake.
- Clippy refuses the objects of the host logic that the app's `clippy.toml`
  lists outside `adapters/`. A new one has to be added to that list.
- The architecture test refuses a port that names GPUI or `torchsnap-ui`,
  and a window that names `adapters/` or `bridge/`.
