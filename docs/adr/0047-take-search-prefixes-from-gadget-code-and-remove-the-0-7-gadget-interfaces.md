# 47. Take search prefixes from gadget code and remove the 0.7 gadget interfaces

Date: 2026-11-21

## Status

Accepted

Amends [6. Dispatch entry actions through gadget commands in fixed slots](0006-dispatch-entry-actions-through-gadget-commands-in-fixed-slots.md)

Amends [16. Give the gadget API its shape and name the manifest ids and permissions](0016-give-the-gadget-api-its-shape-and-name-the-manifest-ids-and-permissions.md)

Amends [26. Version the gadget API in lockstep, declare it in the manifest and evolve the interfaces additively in two packages](0026-version-the-gadget-api-in-lockstep-declare-it-in-the-manifest-and-evolve-the-interfaces-additively-in-two-packages.md)

Amended by [5. Run launcher views as gadget sessions](0005-run-launcher-views-as-gadget-sessions.md): a view has a prefix of its own, which also comes from code and stands in the table of bundled prefixes.

## Context

The gadget package still declared the interfaces `types`,
`setting-events`, `shortcuts`, `messaging` and `tasks` and a search
function the host never called: actions, settings actions, setting
changes, shortcuts and scheduled tasks reached a gadget as events of
`gadget-events.update`. A gadget's manifest could list search prefixes in
`[gadget] prefixes`, and the host filled the list of the bundled gadgets'
prefixes from those manifests while it loaded them and from what a
running bundled gadget described.

## Decision

**The old interfaces are gone.** The gadget package declares none of them,
and the interface gate refuses an import of `torchsnap:gadget/types` as an
unknown interface.

**Search prefixes come from code.** A gadget's prefixes are
`Gadget::PREFIXES`, which `query.describe` reports. A manifest with a
`[gadget] prefixes` key is refused when it loads, after the check of its
API, with a message that names `Gadget::PREFIXES`. A component without
`query` claims no prefix, since `query.describe` is where prefixes are
reported.

**A gadget can leave the search without a prefix.** The manifest table
`[query]` has the key `root`. A gadget with `root = false` answers only
through its prefixes and views, so the host's fan-out for a query without a
prefix does not call it and does not wait for it, and a query with one of its
prefixes still reaches it. A missing table or key means `root = true`: the
host asks the gadget on every keystroke. The key is part of the gadget API
0.13.

**The bundled prefixes are a table.** `gadgets/bundled.toml` lists the
prefixes of each bundled gadget in a `[prefixes]` table, which core
compiles in. The host reserves them whether or not a bundled gadget runs,
and checks a gadget that does not ship with the app against them only
when it describes its prefixes, after its start; one that claims a
prefix under a bundled one is then refused and torn down. A bundled
gadget's own tests fail when its `PREFIXES` differ from its table entry,
and core's bundled gadget tests compare the table with what each built
bundled gadget describes.

## Consequences

- A third-party gadget that claims a prefix under a bundled one runs its
  start before it is refused.
- A gadget that sets `root = false` never shows results for a query typed
  without its prefix, whatever its `query` would answer.
- A new bundled gadget with prefixes needs its entry in the table.
