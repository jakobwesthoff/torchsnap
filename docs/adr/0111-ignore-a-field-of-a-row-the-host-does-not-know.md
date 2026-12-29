# 111. Ignore a field of a row the host does not know

Date: 2026-12-29

## Status

Accepted

Amends [35. Build gadget UI from layout primitives shared by host and SDK and show one inline view above the results](0035-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk-and-show-one-inline-view-above-the-results.md)

Amends [50. Send the gadget UI tree as strict JSON between an author crate and a host crate](0050-send-the-gadget-ui-tree-as-strict-json-between-an-author-crate-and-a-host-crate.md)

## Context

ADR 50 refuses a whole tree that has an unknown field, and ADR 35 says the
same of every wire type. A gadget keeps running on later hosts of its major
version. When such a host drops a field of a row, older gadgets still send
it, and the host would refuse all their rows.

## Decision

The host ignores a field of a row it does not know. This holds for the rows
of a search answer and the entries of a catalog.

A primitive still refuses an unknown field. So do the actions of a row, since
a misspelt slot or a misspelt `destructive` would drop an action or its
confirmation.

## Consequences

- A host can drop a field of a row, and the rows of older gadgets still show.
- A misspelt field of a row goes unnoticed. The Rust SDK has no such case, as
  it writes the fields from its own types.
