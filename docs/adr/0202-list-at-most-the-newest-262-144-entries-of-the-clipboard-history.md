# 202. List at most the newest 262,144 entries of the clipboard history

Date: 2026-12-31

## Status

Accepted

## Context

The launcher shows the clipboard history (ADR 193) as one list, which the
user can scroll from the newest entry to the oldest. The history can have
very many entries, as short texts take little room in its 4 GiB (ADR 194).

A list can't have any length. Torchsnap refuses one that is higher than 2^24
points, as scrolling is no longer exact beyond that.

## Decision

The list holds the newest 262,144 entries. This many rows in the compact
form that the history uses stay below the limit in height. The gadget can
also read the keys of all of them in one query.

A search returns at most as many entries.

## Consequences

- The user reaches older entries only with a search that finds fewer.
- The number depends on the height of a row. When compact rows become higher
  and a list this long no longer fits, a test of the gadget fails, and
  `MAX_KEYS` in its `src/index.rs` has to get smaller.
