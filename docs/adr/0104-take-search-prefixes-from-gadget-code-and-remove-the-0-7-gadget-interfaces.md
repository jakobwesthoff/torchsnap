# 104. Take search prefixes from gadget code and remove the 0.7 gadget interfaces

Date: 2026-11-21

## Status

Accepted

Amended by [109. Give the gadget API 0.11 its shape and the manifest ids and permissions](0109-give-the-gadget-api-0-11-its-shape-and-the-manifest-ids-and-permissions.md)

Amended by [105. Run launcher views as gadget sessions](0105-run-launcher-views-as-gadget-sessions.md) (the bundled prefix table lists view prefixes too)

Amends [100. Evolve the gadget interfaces additively in two packages and check every change against the released copy](0100-evolve-the-gadget-interfaces-additively-in-two-packages-and-check-every-change-against-the-released-copy.md)

Amends [30. WASM plugin messaging API](0030-wasm-plugin-messaging-api.md)

Amends [32. WASM plugin scheduled tasks via host-managed cron
scheduler](0032-wasm-plugin-scheduled-tasks.md)

Amends [55. Dispatch entry actions through gadget commands in fixed
slots](0055-dispatch-entry-actions-through-gadget-commands-in-fixed-slots.md)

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
- A new bundled gadget with prefixes needs its entry in the table.
