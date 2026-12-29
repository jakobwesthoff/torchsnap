---
title: "Switch catalog matching from a synchronous Matcher to a Nucleo async worker"
kind: refactor
component: backend
status: needs-discussion
---

# Switch catalog matching from a synchronous Matcher to a Nucleo async worker

The search uses nucleo's synchronous `Matcher` API. It iterates over all
entries and scores each one on every keystroke. That is fine for small
catalogs such as the Torchsnap Commands gadget's, but it will not scale to
hundreds or thousands of entries (app launcher, contacts, emoji).

## Where the matching happens

`GadgetHost::search_catalogs_static` in
`crates/torchsnap-gadget-host/src/lib.rs` builds one `Matcher` per
search, calls `entries()` on every catalog gadget and scores every entry
against the query. The native app launcher's `entries()`
(`crates/torchsnap-builtin-gadgets/src/app_launcher.rs`) returns every
cached app, so the largest catalog is already the kind this todo worried
about.

Step R4 of the gadget API rebuild (WASM gadgets publish their catalog
instead of answering `entries()` per keystroke, step R4 plan) keeps this synchronous match, now over the
published lists. A WASM gadget's catalog holds up to 20,000 entries
(ADR 105). Its
plan names the match cost per keystroke as unmeasured (risk 1). A
long-lived `Nucleo<T>` fed on publish would fit that model: entries are
injected when a gadget publishes, not re-read per query.

## When to switch

When keystroke-to-result latency becomes noticeable, or a measurement
shows that the per-keystroke match over the app launcher's catalog costs
more than a frame. Measured in-process on 2026-12-17, release build on
the Linux development machine, one `search_catalogs_static` over an app
launcher catalog of 240 apps with keywords: 64 µs median for `Safari`,
198 µs for `set` (54 hits), 418 µs for `s` (176 hits), with
`ui::Matcher` and the shared catalog slice; a frame is 16 ms.

Measured on 2026-12-29, the same way, over synthetic catalogs: at 5,000
entries one search takes 0.6 to 1.7 ms. At 20,000 entries, the most a
published catalog holds, it takes 3 ms with no hit, 6 ms for `s` (9,560
hits) and 7 ms for `set` (5,720 hits). The launcher then sorts the 9,560
hits in 2 ms on the UI thread.

## Proposal

- Replace per-search `Matcher` iteration with a long-lived `Nucleo<T>`
  instance per catalog.
- Entries are injected once (and on catalog updates), not re-scanned
  per query.
- Pattern updates happen on the Nucleo worker thread, and results arrive
  via a notify callback.
- Bridge the notify callback to the search's `ResultSink`
  (`crates/torchsnap-gadget-services/src/host_api/sinks.rs`), which the GPUI launcher reads
  batch by batch (condvar, tokio channel, or similar).

## Open questions

- Whether each catalog gadget gets its own `Nucleo<T>` instance or all
  catalogs share one. Separate instances are cleaner for isolation, a
  shared one is simpler for cross-catalog ranking.
- Whether to expose Nucleo instances to WASM gadgets or keep them
  host-internal. The leaning is host-internal: gadgets provide data, and
  the host owns matching.
- Thread pool sizing for multiple concurrent Nucleo workers.
