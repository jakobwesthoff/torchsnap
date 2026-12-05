# 122. Take search prefixes from gadget code and remove the 0.7 gadget interfaces

Date: 2026-11-21

## Status

Accepted

Amended by [130. Give the gadget API 0.11 its shape and the manifest ids and permissions](0130-give-the-gadget-api-0-11-its-shape-and-the-manifest-ids-and-permissions.md)

Amended by [124. Run launcher views as gadget
sessions](0124-run-launcher-views-as-gadget-sessions.md) (the bundled prefix table lists view prefixes too)

Amends [117. Split the gadget WIT into a host and a gadget package with
optional exports](0117-split-the-gadget-wit-into-a-host-and-a-gadget-package-with-optional-exports.md)

Amends [30. WASM plugin messaging API](0030-wasm-plugin-messaging-api.md)

Amends [32. WASM plugin scheduled tasks via host-managed cron
scheduler](0032-wasm-plugin-scheduled-tasks.md)

Amends [55. Dispatch entry actions through gadget commands in fixed
slots](0055-dispatch-entry-actions-through-gadget-commands-in-fixed-slots.md)

## Context

Up to gadget API 0.7 the gadget package still declared the interfaces
`types`, `setting-events`, `shortcuts`, `messaging` and `tasks` and the
`search.execute` function. The host called none of them: actions,
settings actions, setting changes, shortcuts and scheduled tasks reached a
gadget as events of `gadget-events.update`. A gadget's manifest could list
search prefixes in `[gadget] prefixes`, and the host filled the list of
the bundled gadgets' prefixes from those manifests while it loaded them
and from what a running bundled gadget described.

## Decision

**The interfaces go.** Both packages move to 0.8.0. The world imports the
host services, `tree`, `ui-types` and `catalog`, and exports `lifecycle`
(required), `gadget-events` and `search`, whose only function was
`search`. The 0.11 API renames it `query` (ADR 130). `types`, `setting-events`, `shortcuts`, `messaging`, `tasks`
and `search.execute` are gone, and the interface gate refuses an import
of `torchsnap:gadget/types` as an unknown interface. `messaging` has no
replacement; a `[schedules.<id>]` table fires the `scheduled` event, with its
cron schedule as before, and `[[tasks]]` is refused (ADR 130). The SDK drops the traits and macros of the old
interfaces and the `Gadget::handle_message` hook, and its `EntryIcon`
gives way to the model crate's `Icon`. `old-api-gadget` keeps the 0.1
import refusal under test, and the fixture `previous-api-gadget`, which
imports nothing and exports the 0.7 interfaces, keeps the export
refusal with the "made for an older version" wording under test.

**Search prefixes come from code.** A gadget's prefixes are
`Gadget::PREFIXES`, which `query.describe` reports. A manifest
with a `[gadget] prefixes` key is refused when it loads, after the check
of its API and level, with a message that names `Gadget::PREFIXES`. A
component without `query` claims no prefix, since `query.describe` is where
prefixes are reported.

**The bundled prefixes are a table.** `gadgets/bundled.toml` lists the
prefixes of each bundled gadget in a `[prefixes]` table, which core
compiles in. The host reserves them whether or not a bundled gadget runs,
and checks a gadget that does not ship with the app against them only
when it describes its prefixes, after its start; one that claims a
prefix under a bundled one is then refused and torn down. A bundled
gadget's own tests fail when its `PREFIXES` differ from its table entry,
and core's bundled gadget tests compare the table with what each built
bundled gadget describes.

ADRs 118, 119, 121 and 77, which exist only on the rewrite branch, are
edited in place where they named a removed interface as current.

## Consequences

- A gadget built for API 0.7 does not load until it is rebuilt.
- A third-party gadget that claims a prefix under a bundled one runs its
  start before it is refused.
- A new bundled gadget with prefixes needs its entry in the table.
