---
title: "Match catalog entries with ui::Matcher instead of the host's own nucleo code"
kind: improvement
component: gadget-host
status: needs-discussion
origin: review
tags: [performance, simplification]
---
# Match catalog entries with ui::Matcher instead of the host's own nucleo code

Found on 2026-12-15 while checking a draft of the host internals doc against
the code. The host matches catalog entries with nucleo in code of its own,
`GadgetHost::search_catalogs_static` in
`crates/torchsnap-gadget-host/src/lib.rs`, while WASM gadgets use
`ui::Matcher` (`gadgets/gadget-ui/src/matcher.rs`). Both run the same nucleo
configuration, but they score keywords differently, the host computes
highlights for every match, and the host's highlights are wrong for titles
with combining marks. One matcher for both removes the second copy and makes
a gadget's scores comparable to the catalog's, as the author docs already
claim.

## Today

Same in both: nucleo-matcher 0.3.1, `Config::DEFAULT` with
`prefer_prefix = true`, `Pattern::parse(query, CaseMatching::Smart,
Normalization::Smart)`, one matcher per query. The host crate already depends
on `torchsnap-gadget-ui`, which exports `ui::Matcher`.

Different:

- Keywords. The host scores the title; only when the title misses, it scores
  `"<title> <keywords...>"`, built with `format!` per entry.
  `ui::Matcher::score(texts)` scores each text on its own and takes the best,
  then the texts joined once more into a reused buffer. With the title and the
  keywords as its texts, a keyword that matches better than the title scores
  higher than the host scores it today.
- Highlights. The host runs `pattern.indices` on every matched entry and
  converts the indices with `Utf16Positions::from_graphemes`
  (`crates/torchsnap-base/src/unicode.rs`), which reads them as grapheme
  positions. For a text whose graphemes all start with an ASCII character but
  which holds combining marks (`Cafe\u{301} noir`), nucleo 0.3.1 matches the
  bytes and returns byte offsets (`Utf32Str::new`). `ui::Matcher::highlights`
  handles that case (`matched_chars`, tests
  `highlights_count_a_combining_mark_as_a_char` and
  `a_matched_grapheme_lights_every_char_of_it` in
  `gadgets/gadget-ui/src/matcher_tests.rs`); the host does not, so such a
  title gets wrong highlights. Read in the code, not reproduced (2026-12-15).
  `clean_line` does not normalise to NFC.
- Allocations per keystroke on the host path: `clean_line` returns a new
  `String` per entry, also for a plain line; `format!` per entry whose title
  misses; `title_indices.clone()` per hit. Before that, `entries()` copies
  every catalog: the WASM bridge with `.to_vec()` of the published list
  (`WasmGadgetBridge::entries` in `crates/torchsnap-gadget-runtime/src/bridge.rs`),
  the app launcher by building every entry with cloned strings
  (`crates/torchsnap-builtin-gadgets/src/app_launcher.rs`, `Search::entries`).
  `ui::Matcher::score` borrows its texts and builds nothing.

No allocation test covers either matcher;
`crates/torchsnap-base/tests/search_allocations.rs` covers the console filter.

The author docs say gadgets rank with "`ui::Matcher`, the matcher of
Torchsnap's catalog" (torchsnap-docs:
`src/content/docs/development/search.mdx`, "Ranking with the matcher").

## Proposal

`search_catalogs_static` builds one `ui::Matcher` per search, scores each
entry with `matcher.score`, and takes highlights with `matcher.highlights` on
the cleaned title. The `nucleo-matcher` dependency of
`torchsnap-gadget-host` goes. Then cut the copies the per-keystroke path
makes: hand the catalogs out as shared slices (`Arc<[CatalogEntry]>`, which
`PublishedCatalog::snapshot` already returns) instead of `Vec`s, and clean a
title only where it is not plain.

## Open questions

- Keyword scoring: take `ui::Matcher`'s rule (best of title and each keyword,
  then all joined), or keep the host's (title first, title plus keywords only
  when the title misses). The first changes catalog scores; the second needs
  a second scoring method on `ui::Matcher`.
- Measure before and after with `tools/bench-speed` on the app launcher's
  catalog, and add an allocation test for the catalog path, as
  `search_allocations.rs` does for the console filter.

## Done when

- `search_catalogs_static` uses `ui::Matcher`; the host has no nucleo code of
  its own.
- A test shows a decomposed title (`Cafe\u{301} noir` against `noir`) with
  the right highlights; it fails before the change.
- The host's catalog tests pass with the keyword rule chosen above.

## Relations

- Relates to: [Switch catalog matching from a synchronous Matcher to a Nucleo async worker](01KMJE4D33DGMNRZ4XSG3B2J95-switch-catalog-matching-from-a-synchronous-matcher-to-a-nucleo-async.md), same function, the other direction
