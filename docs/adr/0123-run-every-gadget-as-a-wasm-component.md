# 123. Run every gadget as a WASM component

Date: 2026-12-31

## Status

Accepted

Amends [5. Run launcher views as gadget sessions](0005-run-launcher-views-as-gadget-sessions.md)

Amends [15. Settings pages are data, gadget settings are declared in the manifest and a gadget's view can stand on its page](0015-settings-pages-are-data-gadget-settings-are-declared-in-the-manifest-and-a-gadget-s-view-can-stand-on-its-page.md)

Amends [35. Build gadget UI from layout primitives shared by host and SDK and show one inline view above the results](0035-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk-and-show-one-inline-view-above-the-results.md)

Amends [41. Errors: thiserror at crate boundaries, anyhow with context inside](0041-errors-thiserror-at-crate-boundaries-anyhow-with-context-inside.md)

Amends [44. Run a gadget's calls on a lane and its async work in tasks](0044-run-a-gadget-s-calls-on-a-lane-and-its-async-work-in-tasks.md)

Amends [46. Publish a gadget's catalog instead of asking for it](0046-publish-a-gadget-s-catalog-instead-of-asking-for-it.md)

Amends [48. Draw large collections, grids, details and images in launcher views](0048-draw-large-collections-grids-details-and-images-in-launcher-views.md)

Amends [69. Name the systems a gadget runs on in a platforms key of the manifest and cut the gadget API at 0.16](0069-name-the-systems-a-gadget-runs-on-in-a-platforms-key-of-the-manifest-and-cut-the-gadget-api-at-0-16.md)

Amends [77. Let gadgets open and copy only within 30 seconds of a user action](0077-let-gadgets-open-and-copy-only-within-30-seconds-of-a-user-action.md)

Amended by [128. Ship no native gadgets](0128-ship-no-native-gadgets.md): no native gadget will be released again, code that serves only them is removed, and only a prototype may still be native.

## Context

The clipboard history was the last gadget compiled into the app (ADR 122).
For such a native gadget the host kept a second way to run its views and
their tasks and to describe it in Settings, with tests of its own.

## Decision

Every gadget is a WASM component, and the host has no second kind of
gadget. What a gadget needs from the system becomes part of the gadget API.

The trait `Gadget` stays. The runtime's bridge is its only implementation
in the app, and the host's tests put their fake gadgets behind it.

What the amended records say about native and built-in gadgets no longer
holds:

- ADR 5: only a WASM gadget has views.
- ADR 15: Settings read a gadget's settings page from its manifest. No
  gadget answers a settings action from code of the app.
- ADR 35: a gadget's display name may not read as "Torchsnap" or as the name of
  a bundled or an installed gadget. There are no names of native gadgets to
  compare it with.
- ADR 41: no gadget is registered from code, so there is no failed
  registration to record.
- ADR 44: a view's tasks run inside its component. None runs on the
  host's runtime, and the `send-tasks` feature is gone.
- ADR 46: `entries()` stays on the trait, and the bridge answers it from
  the catalog the gadget published.
- ADR 48: only the SDK logs the node count of a tree the host refuses. A
  hand-built tree still states its `total`.
- ADR 69: a gadget names its systems in its manifest and nowhere else.
- ADR 77: the rule holds for every gadget. A link the user clicks in a
  view still needs no recent user action.

## Consequences

- Views, tasks and links each have one path through the host.
- Settings shows no "Built-in" badge any more.
- You can no longer build a gadget inside the app to try an idea. What the
  idea needs from the system has to be an interface of the gadget API
  first.
