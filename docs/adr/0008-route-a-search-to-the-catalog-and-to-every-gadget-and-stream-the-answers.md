# 8. Route a search to the catalog and to every gadget, and stream the answers

Date: 2026-03-25

## Status

Accepted

Amended by [6. Dispatch entry actions through gadget commands in fixed slots](0006-dispatch-entry-actions-through-gadget-commands-in-fixed-slots.md): a row carries up to six actions in fixed slots, each with a command the host passes back unchanged.

Amended by [33. Build the UI in GPUI and split the host into crates with a fixed layering](0033-build-the-ui-in-gpui-and-split-the-host-into-crates-with-a-fixed-layering.md): results reach the launcher through the result sink of `LauncherPort` instead of a Tauri channel.

Amended by [35. Build gadget UI from layout primitives shared by host and SDK and show one inline view above the results](0035-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk-and-show-one-inline-view-above-the-results.md): an answer holds a tree of rows and an optional inline view, and a refresh can replace or remove either.

## Context

Gadgets fall into two kinds. Some give a finite, known list of entries (apps,
system commands, emoji) which the host can filter and rank at once. Others
cannot give a full list and generate or filter their results from the raw
query (a calculator, a web search), and their response time varies. A search
that waits for the slowest gadget would show nothing until it answers. A
prefix such as `:` for emoji or `=` for the calculator makes the owning gadget
the only one that should answer, and a gadget such as the calculator needs
both its prefix and a share in general queries.

## Decision

**One `Gadget` trait.** A gadget offers a catalog (`entries()`), an answer to
a query (`search()`) or both, and has one set of lifecycle methods. The host
checks what each returns to decide how to route. A WASM gadget publishes its
catalog with `catalog.publish` (ADR 46) and answers a query with the export
`query.answer`.

**The host filters catalogs, a gadget filters its own answer.** The host
matches every gadget's catalog entries against the query with nucleo, title
first and then the entry's keywords, in Rust. A query gadget does its own
matching and scoring, and the host merges its rows without filtering them
again. The host sets the source of every row to the id of the gadget that
sent it, so a gadget cannot name another gadget as its source.

**A search streams.** `GadgetHost::run_search` sends its results through a
`ResultSink` (`torchsnap-gadget-services/src/host_api/sinks.rs`): the catalog first as one
message, then the answer of each query gadget as it arrives, the inline view,
notes and refreshes, and `Done` last. The launcher keeps one batch per source.
A new query starts a new search. When the launcher drops the search's handle,
the sink answers `SinkClosed`, which tells the host to stop sending.

**A prefix routes exclusively.** A query that starts with a prefix a running
gadget claims goes to that gadget alone, with the prefix stripped, and
the matched prefix is passed along. No catalog search runs and no other gadget
is asked. The longest matching prefix wins. When two gadgets claim the same
prefix, the gadget that ships with the app keeps it, else the one that started
first, else the one in the earlier slot, and the other keeps its other
prefixes. A gadget's prefixes come from its code (ADR 47).

**Without a prefix, everyone answers.** Every running gadget is asked, also a
gadget that has prefixes. A gadget with nothing to add for the query answers
`none` and the host sends no batch for it.

**An answer is rows and an inline view.** A query answer holds the rows and,
with the `inline-view` permission, one inline view for the space above the
results (ADR 35).

## Consequences

The catalog shows at once, however slow a query gadget is. A gadget that
registers a prefix and does not want to take part in general queries answers
`none` when its query has no prefix.
