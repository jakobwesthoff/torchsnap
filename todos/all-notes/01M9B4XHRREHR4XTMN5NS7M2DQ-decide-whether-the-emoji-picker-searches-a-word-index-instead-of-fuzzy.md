---
title: "Decide whether the Emoji Picker searches a word index instead of fuzzy matching"
kind: improvement
component: gadgets
status: needs-discussion
horizon: someday
origin: discussion
tags: [performance, ux]
---
# Decide whether the Emoji Picker searches a word index instead of fuzzy matching

The Emoji Picker matches fuzzily with nucleo: `:kiss` lists every emoji
whose texts hold k, i, s, s in that order anywhere, 182 of them. On
2026-12-08 a replacement was designed, reviewed, prototyped and measured:
an in-memory index of the words in shortcodes, names and keywords, which
matches whole words, word starts and, from three characters, parts of
words. `:kiss` then lists the 21 emoji with a word starting "kiss". The
work stopped before it was finished. The reason was speed, and the speed
problem turned out to have another cause. This todo keeps everything
needed to pick it up again or drop it.

## Why it stopped

The index started as a fix for latency. On the Mac, each key from `:k`
on took about 80 ms in the picker's WASM call. An analysis then found
the cause in commit `5a3d43546` ("Rank the emoji picker's matches with
the model crate's matcher", beta.2 to beta.4). It sends both passes
through `ui::rank`, which runs `clean_line` twice on about 15 100 texts
per key. With the v0.16.0 code the same nucleo search took 2.8 ms per key
(measured as WASM on Linux, x86). The cleaning is fixed for every
gadget: an ASCII fast path in `clean_line` (`0eb1c5b6c`), and `ui::Matcher`
(`76a9d3d81` to `6ec322cf8`) replaced `ui::rank`: it scores borrowed texts and
cleans and lights only the rows it shows.

Jakob then decided to keep fuzzy matching (asqr 251, 2026-12-08). The
open question is whether the index's better results are worth building
it anyway, now that speed no longer argues for it.

## Trade-off

| | fuzzy (`ui::Matcher`) | word index |
|---|---|---|
| search per key | `k` 2.2 ms, `kiss` 3.0 ms (WASM on Linux, with the shown cells) | `k` 0.14 ms, `kiss` 0.40 ms (same bench); index build 12 ms in WASM per start |
| `:kiss` | 182 emoji, letters scattered | 21, all with "kiss…" |
| typo `:kss` | finds "kiss" | nothing |
| order | nucleo score plus frecency bonus | fixed rules, see below |
| memory | none extra | index 140 KB, WASM linear memory +6 pages (384 KiB) |

## Decisions made along the way (asqr rounds 242 to 250)

- In memory in the gadget, not SQLite. SQLite FTS5 with the trigram
  tokenizer would allow in-word search from 3 characters, but it needs
  `[storage.sql]`, an import and versioning, and the data is small.
- Built in the picker as its own module; moved to `gadget-ui` only when
  a second gadget wants it.
- Hits inside words from three characters (`IN_WORD_MIN_CHARS` = 3). At
  two, in-word hits are mostly chance pairs: `an` starts a word in 187
  emoji and sits inside one in 640 more.
- No narrowing while typing: the search itself is 0.1 ms; what remains
  is building and sending the cells.
- Frecency orders only within a grade: a much-used emoji no longer
  passes a better match (`grinning` keeps 😀 before a used 😄).
- Query words shorter than three characters: whole word and prefix
  count as one kind and word length does not count, so two-letter
  country codes do not jump ahead (`:st` showed nine flags before any
  star, `:ro` put 🇷🇴 before 🚀). Jakob's condition: at most 20 lines of
  code; the build took about 8.
- Module layout and names (asqr 250): module `search` in
  `gadgets/app-torchsnap-emoji-picker/src/` with `words.rs`, `index.rs`, `query.rs`,
  `hits.rs`, `order.rs`, `highlights.rs`, `tests.rs`; `lib.rs` keeps only
  gadget, view and catalogue. Rename `Index` to `WordIndex` and
  `EmojiData` to `CatalogueEntry` (its own commit first); `Found.index`
  becomes `entry`, `subtitle_highlights` becomes `name_highlights`. No
  benchmark in the crate: a counting `#[global_allocator]` would apply to
  every unit test.

## The design (reviewed by four models)

Words: lowercase one char to one (`nucleo_matcher::chars::to_lower_case`),
fold each char with `nucleo_matcher::chars::normalize` (accents, so
`turkiye` finds 🇹🇷 and `crepe` finds 🥞), map `’` to `'` (`o'clock`
finds the clocks), split at whitespace `_` `-` `,` `:` `.`; a `-` or `+`
before a digit at a word start stays (`+1`, `-1`). The same rule serves
index and query. The picker gets `nucleo-matcher = "0.3.1"` as a direct
dependency (MPL-2.0, already in `Cargo.lock` through gadget-ui).

Index: built once at gadget start from every entry with a shortcode: the
words of each shortcode, the label and each tag. One sorted list of
distinct folded words (4431, 26 KB of text) in flat buffers, each word
with its references `(entry u16, field u8, shortcode position u8, start
u8)`, 6 bytes.

Match: every query word must hit a word of the entry in any field, as a
prefix (binary search) or, from three characters, inside the word
(linear scan over the 26 KB). A query without words browses as today.
There is no matcher syntax: `^` and `!` are words.

Order: one key with derived `Ord`, no weights, first difference wins:
exact shortcode (the query's sorted words equal a shortcode's sorted
words, so `heart` → ❤️ before 😍, `face cat` → 🐱), sum of kind ranks
(whole word, prefix, in-word), sum of field ranks (shortcode, name,
keyword), frecency, sum of hit word lengths, catalogue order. Sums keep
the order independent of word order.

Cell: the title is the shortcode hitting the most query words, then the
best grade, then the earliest (`grinning_face` shows `:grinning_face:`).
Highlights in title and name are the union of the hit parts as UTF-16
offsets, sorted and without duplicates; the host refuses offsets that
are not strictly ascending (`gadgets/ui-kit/src/primitives.rs`).

Examples to test: `kiss` 21, `kss` none, `red heart` 3 (❤️ and 🫀, then
❤️‍🔥 through the keyword "sacred"), `art` 102 (9 starting "art" first),
`heart` ❤️ first, `face cat` 🐱 first, `+1` 👍, `o'clock` 12,
`turkiye` 🇹🇷, `k` 114, `heart kissing` 😘 with ascending highlights,
`smi` with 😃 used puts 😃 before 😄, `st` and `ro` no flag first.

Existing tests in `gadgets/app-torchsnap-emoji-picker/src/tests.rs` that expect fuzzy
hits, call `match_entries` or read its score are rewritten, not deleted;
the empty-query test keeps only whitespace.

## Measured (2026-12-08)

Mac, release bundle, real WASM, median of 10: gadget call `:k` 77 → 7.3
ms, `:ki` 82 → 3.7, `:kiss` 82 → 3.3, `:smile` 83 → 3.9, `:heart` 84 →
3.8, `:e` 60 → 14 (259 matches; the rest is cell building). Text change
to tree `:kiss` 84 → 4.9 ms. Natively: search under 0.25 ms against 13
to 25 ms, index build 5 ms, 140 318 bytes kept, build peak 1.39 MB.
Gadget file 366 KB against 419 KB. Not measured: a profile with
frecency history (`find` reads `used_emoji` twice per key).

## Where the work is

- `emoji-index-0001-*.patch`: the measured prototype with the `old-search` feature and the native bench (one commit).
- `emoji-index-0002-*.patch`: work in progress on top of it, the `search` module as designed, with words, index, hits, order and highlights written and tested; `search::find`, which joins them, is a stub (33 of 70 tests passed). The renames of asqr 250 are not done yet. Not reviewed, stopped, not merged.
- Both patches are made against `31fcafcf0` (main of 2026-12-07) and touch `gadgets/emoji-picker` and `gadgets/Cargo.lock` only. That directory is `gadgets/app-torchsnap-emoji-picker` since `cad360e65`, and the gadget has changed with the API cuts from 0.14 to 0.18, so change the paths in the patches first, then apply them with `git am --3way` and expect conflicts in `lib.rs` and `tests.rs`.
- The full spec (`emoji-index-spec.md`), the review ledger (26 findings, 19 distinct, `emoji-index-review-ledger.md`) and the measurements (`emoji-index-mac-results.md`, `emoji-latency-report.md`) are attached to this todo.

## Revisit when

The fuzzy results feel too loose in daily use (long lists for short
queries, the wanted emoji not near the top), or a second gadget needs a
word index over a catalogue.

