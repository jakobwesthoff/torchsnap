# 46. Publish a gadget's catalog instead of asking for it

Date: 2026-11-21

## Status

Accepted

Builds on [35. Build gadget UI from layout primitives shared by host and SDK and show one inline view above the results](0035-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk-and-show-one-inline-view-above-the-results.md)

Amended by [104. Match the catalogs again when a gadget publishes a new one](0104-match-the-catalogs-again-when-a-gadget-publishes-a-new-one.md): a new catalog is matched against the query on screen, not only from the next key press on.

Amended by [105. Give catalogs and query answers row limits of their own](0105-give-catalogs-and-query-answers-row-limits-of-their-own.md): a catalog holds at most 20,000 entries, not 512, and has caps of its own.

Amended by [123. Run every gadget as a WASM component](0123-run-every-gadget-as-a-wasm-component.md): `entries()` answers from the published catalog for every gadget, as there are no native ones.

## Context

A gadget's catalog is the list of always-on entries the host matches
against every query without a prefix. The host called the `search.entries`
export of every running WASM gadget on each keystroke, and behind a lane
call that had run for more than 250 ms it answered the list the gadget had
returned last.

## Decision

**A gadget publishes its catalog.** The gadget package gains the imported,
ungated interface `catalog` with one function, `publish(entries: tree)`,
which replaces the gadget's whole catalog. The tree is JSON text (ADR 50)
whose root is an object with the required field `items`. An empty list
clears it. The WIT has no `search.entries` and no `catalog-entry` record.
Native gadgets keep `entries()`.

**The host keeps the list per instance.** Each instance has its own store,
built with it. The list dies with the instance when the gadget is turned
off, crashes or is removed, and a publish from an instance that is going
away reaches only that instance's store. The host's catalog search reads
the current instance's list without a guest call and without the instance
or store lock, so it answers at once while a lane call runs or a start
builds its instance.

**A publish is checked like the rows of a search answer.** The tree passes
the validator with `Caps::HOST`, so a catalog of more than 512 entries,
a tree over 2 000 nodes or 2 MiB of text and a row that breaks a rule of
the rows of a search answer are refused. A refused tree leaves the previous
list in place and writes one `gadget.catalog` warn record. A tree the host
refuses never traps the call; a tree whose lift passes the hostcall fuel
(ADR 45) fails the call like any other lift. `publish` may be called from
every export. An item's score and highlights
are ignored, since the host scores and highlights each entry against the
query itself. Icons pass the host's icon gate when the host first reads a
newly published list, not inside the guest call, and again at each read
while an app icon of the list does not resolve.

**A new list counts from the next keystroke.** A publish does not match
the query on screen again, and `rerun-query` asks only the gadget's
`query.answer` again.

**In the SDK the catalog is a declaration.** `Gadget::catalog(&self) ->
Vec<ui::Item<Msg>>` returns the whole list. The SDK asks for it after
`start` and at the end of every call that can change the gadget's value
(`enable`, `gadget-events.update`, and `query.answer` when a task it started
delivered a message to `update`), once per call, and publishes it only when
the encoded tree differs from the one it published last. A search that
ran no update asks for nothing. Each instance on the host starts with an
empty catalog, so a start publishes again. The test harness ends its calls the same
way; `testing::catalog` returns the declared list and fails when it
differs from the published one, when the host would refuse the tree or
when an action's message does not survive its JSON.

## Consequences

hello-world and template declare their catalog with `ui::item`. The SDK's
`CatalogEntry` and the old `Search::entries` are gone.
