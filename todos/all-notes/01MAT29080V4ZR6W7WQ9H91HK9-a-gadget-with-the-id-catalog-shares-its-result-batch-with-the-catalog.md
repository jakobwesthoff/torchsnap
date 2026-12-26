---
title: "A gadget with the id `catalog` shares its result batch with the catalog"
kind: bug
component: backend
impact: low
origin: review
tags: [cleanup]
---
# A gadget with the id `catalog` shares its result batch with the catalog

Found as by-catch in the cleanup review of 2026-12-26 by one reviewer. The launcher keys the result batches of a search by a string, and the catalog's batch and a gadget's batch can get the same string. Then one batch replaces the other, and either the gadget's rows or every catalog row (applications, commands) is missing from the list.

## Problem

Read in the code at `24206be76` at both ends, not reproduced (2026-12-26).

- `convert_message` in `crates/torchsnap-app/src/adapters/launcher.rs` turns the host's typed `ResultSource` into a `String`: `ResultSource::Catalog` becomes `"catalog"`, `ResultSource::Gadget { id }` becomes the id.
- `ResultSet::apply_batch` in `crates/torchsnap-app/src/windows/launcher/results.rs` finds the batch to replace by that string.
- `validate_gadget_id` in `gadgets/gadget-manifest/src/lib.rs` accepts `catalog`: lowercase letters, digits and hyphens, no hyphen at an edge. The reserved ids are those of the shipped gadgets only.

Input: install a gadget with `id = "catalog"` that answers a query with rows, then type a query that also matches an application.

## Impact

Low. It needs a gadget with exactly that id. No shipped gadget has it.

## Suggested fix

Test first: a `ResultSet` (or the adapter) test with a catalog batch and a batch of a gadget named `catalog`, expecting both. Then keep the source typed: `SearchMessage::Results.source` and the batch key are the host's `ResultSource` (it needs `PartialEq`), and `Refreshed` keeps its `GadgetId`. No reserved word is needed.

Effort: small.

## Relations

- Relates to: [Use the host's view message, excerpt, open request and session id in the app's ports instead of copies of them](01MAT29046SB67EH54J0QYRYW6-use-the-hosts-view-message-excerpt-open-request-and-session-id-in-the.md), the same kind of change in the same files
