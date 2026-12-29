# 104. Match the catalogs again when a gadget publishes a new one

Date: 2026-12-29

## Status

Accepted

Amends [44. Run a gadget's calls on a lane and its async work in tasks](0044-run-a-gadget-s-calls-on-a-lane-and-its-async-work-in-tasks.md)

Amends [46. Publish a gadget's catalog instead of asking for it](0046-publish-a-gadget-s-catalog-instead-of-asking-for-it.md)

## Context

The host matched the catalogs once for each query. A catalog that a gadget
published while its query was on screen counted from the next key press
(ADR 46). The refresh of ADR 44 asked one gadget's `query.answer` again
and never matched a catalog.

## Decision

**The rows of a search come from sources, and each can be out of date.** A
source is one gadget's answer, or the catalogs of all gadgets as one. The
host asks a source that is out of date again for the query on screen and
sends the answer as `Refreshed`, which replaces that source's rows.

**The rules of the refresh hold for every source** (ADR 44): at most one
run per 250 ms, none while the source answers a key press, and none for a
search that has moved on.

**A publish the host takes makes the catalog rows out of date.** A gadget
does nothing for it, and the gadget API does not change. A search behind a
prefix, the query of a view and an empty query match no catalog, so a
publish changes nothing on screen then.

## Consequences

A gadget that publishes often costs a match of every catalog at most four
times a second while the launcher shows a query.

The catalog rows of a gadget that stops stay on screen until the next key
press.
