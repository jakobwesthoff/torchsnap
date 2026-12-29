# 106. List and open applications and settings panes through one interface

Date: 2026-12-29

## Status

Accepted

Amends [15. Settings pages are data, gadget settings are declared in the manifest and a gadget's view can stand on its page](0015-settings-pages-are-data-gadget-settings-are-declared-in-the-manifest-and-a-gadget-s-view-can-stand-on-its-page.md)

Amends [39. Cross threads through a main-thread queue, reach core through one port per model and run blocking calls on core's pools](0039-cross-threads-through-a-main-thread-queue-reach-core-through-one-port-per-model-and-run-blocking-calls-on-core-s-pools.md)

Amends [77. Let gadgets open and copy only within 30 seconds of a user action](0077-let-gadgets-open-and-copy-only-within-30-seconds-of-a-user-action.md)

Amends [96. Name where an icon comes from by its type on the wire, in the manifest and in the host](0096-name-where-an-icon-comes-from-by-its-type-on-the-wire-in-the-manifest-and-in-the-host.md)

## Context

The application list and the list of settings panes are native gadgets. A
WASM gadget could neither learn what is installed nor open it.

## Decision

Applications and settings panes get one import interface, `launchables`:

- `start-list` takes a kind, `application` or `settings-pane`, and returns a
  request. `take-list` reads the entries after the request's `completed`
  event.
- `open` opens an entry of the last list of its kind. It needs a user
  interaction in the last 30 seconds, as `open-path` does (ADR 77), and waits
  for the system at most until the deadline of the gadget's call (ADR 45).
- `[permissions] launchables` names the kinds a gadget may list and open. The
  host checks the kind on every call, and the install review shows one line
  for each kind.

Each `start-list` reads the system again. The host hands out no system name to
act on: an entry has an `id`, the storage key of the system's name, and the
reference of its icon. The host remembers what stands behind those of the last
list of each kind, and refuses any other.

The wire `Icon` gets the variant `Launchable`, which holds such a reference
(ADR 96). The host turns it into the picture, or into a glyph until the
picture is drawn. It draws in rows only and needs the permission.

## Consequences

- A gadget with the permission can see what is installed. The install review
  says so.
- Each list reads the system again, so a gadget has to keep what it got.
- A settings pane can carry a template icon, so a gadget's row can show one
  (ADR 96 kept those for the host's own gadgets).
- A gadget view or an inline view cannot draw a launchable's icon.
