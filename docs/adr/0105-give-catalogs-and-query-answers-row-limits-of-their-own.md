# 105. Give catalogs and query answers row limits of their own

Date: 2026-12-29

## Status

Accepted

Amends [35. Build gadget UI from layout primitives shared by host and SDK and show one inline view above the results](0035-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk-and-show-one-inline-view-above-the-results.md)

Amends [46. Publish a gadget's catalog instead of asking for it](0046-publish-a-gadget-s-catalog-instead-of-asking-for-it.md)

Amends [50. Send the gadget UI tree as strict JSON between an author crate and a host crate](0050-send-the-gadget-ui-tree-as-strict-json-between-an-author-crate-and-a-host-crate.md)

## Context

A catalog, the rows that answer a query and a list of a view shared one
limit of 512 rows and the caps of `Caps::HOST` (ADR 35, 46, 50). A view
draws every frame from its tree. The result list draws only the rows on
screen.

## Decision

**Each has a limit of its own.** A published catalog holds at most 20,000
entries, the rows that answer a query at most 1,024, and a list of a view
512 as before.

**Catalogs and answers are checked with caps of their own.**
`Caps::CATALOG` and `Caps::ANSWER` raise the node and text caps, and the
catalog's also the cap on list elements, so that a list filled to its row
limit with ordinary rows passes. `Caps::HOST` stays the caps of a view, an
inline view and a stats page. A test publishes a full catalog and sends a
full answer of ordinary rows through a component.

**The SDK cuts each list at its limit** and warns, as it did at 512.

**A missed app icon is looked up alone.** The host keeps the resolved
catalog and asks the icon cache again only for the entries whose app icon
did not resolve.

## Consequences

A gadget can publish a list of the size of an installed-application list.
The host matches every entry on each key press, so the cost of a key press
grows with the size of the catalogs.

The text caps of catalogs and answers lie above the 512 KiB that a frame of
a view is measured for.

The JSON byte cap of 16 MiB lies above every tree within the data caps of
`Caps::HOST` and `Caps::ANSWER`. A catalog whose text is mostly escapes
meets it before its text cap.
