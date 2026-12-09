# Emoji picker: word index instead of fuzzy ranking (spec, 2026-12-08)

Reviewed adversarially by four models on 2026-12-08; the ledger is
`review-ledger.md`, the counts come from `count.py` in this folder.
Jakob decided the two open points in asqr 247.

## Why

Typing `:kiss` feels sluggish from `:k` on. Measured on the Mac (release
bundle, fresh profile; `design/emoji-latency/report.md`): text change to
tree 81 to 84 ms per key from `:k` on, of which 78 to 82 ms is the
gadget's WASM call. `:` alone (no ranking, only building the grid) takes
18 ms, its WASM call 11 ms. Each key runs two fuzzy passes of
`ui::rank` (nucleo, `gadgets/gadget-ui/src/filter.rs`) over all 2900
shortcodes and then over name and keywords of the remaining entries
(`gadgets/emoji-picker/src/lib.rs`, `match_entries`). The ranking cost
does not depend on how many emoji match.

## Decisions already made (Jakob, asqr rounds 242 to 246)

- Give up fuzzy matching for a word index; much faster matters more.
- The index lives in memory in the gadget, not in SQLite: estimated
  about 0.25 MB (see "Size"), no storage permission, no import, no
  versions. SQLite stays the fallback if real measurements disappoint.
- Built in the emoji picker as its own module; moved to `gadget-ui` only
  when a second gadget wants it.
- Hits inside a word too, for query words of at least three characters
  (`IN_WORD_MIN_CHARS` = 3). At two, in-word hits are mostly chance letter
  pairs: `an` starts a word in 187 emoji and sits inside a word in 640
  more.
- Narrowing while typing (rank only the previous hits) is not built now;
  decided after measuring.
- Real measurements of speed and memory before the design is final
  (prototype running in parallel).

## Words

One function turns any text into words, for the index and for the query
alike:

1. Lowercase.
2. Fold each character on its own with nucleo's
   `nucleo_matcher::chars::normalize` (accented Latin letters to their
   base letter: `türkiye` → `turkiye`, `crêpe` → `crepe`), and map `’`
   (U+2019, which the data uses) to `'` (which a keyboard types). Both
   map one character to one, so offsets into the source text stay valid.
   The picker gets `nucleo-matcher = "0.3.1"` as a direct dependency, the
   version `gadget-ui` already uses (no new crate in `Cargo.lock`).
3. Split at whitespace, `_`, `-`, `,`, `:` and `.`. A `-` or `+` directly
   before a digit at the start of a word belongs to the word (shortcodes
   `+1`, `-1`). Every other character stays in the word (`!!`, `!?`,
   `o'clock`).

So the label `kiss: woman, man` gives `kiss`, `woman`, `man`; `10:00`
gives `10` and `00`. Side effect: the query `1:30` also finds 10:30,
11:30 and 12:30, below the exact one.

## What is indexed

At gadget start, once, from the parsed catalogue (`parse_emoji_data`),
for every entry that has a shortcode (entries without one are never
shown today either), the words of

- each shortcode (field `Shortcode`, with the shortcode's position in
  the entry's list),
- the label (field `Name`),
- each tag (field `Keyword`).

The index is one sorted list of distinct folded words (folded before
sorting, so the binary search works on folded words). Each word carries
its references, packed as (entry `u16`, field `u8`, shortcode position
`u8`, offset of the word in its source text `u8`). The data fits: 1958
entries, at most 4 shortcodes per entry, longest source text under 50
characters.

Counted with this rule (`count.py`): 4431 distinct words, 26 308 bytes of
word text, 19 929 references (each occurrence), 11 951 distinct
(word, entry) pairs.

## Size

Estimate for wasm32: word text 26 KB, one `String` and one `Vec` header
per word 4431 × 24 B ≈ 106 KB, references 19 929 × 5 B ≈ 100 KB (6 B with
padding: 120 KB). Together about 0.25 MB before allocator overhead.

Measured with the prototype (`notes.md`, `mac-results.md`): the index
holds 140 318 bytes after the build (peak 1.39 MB during the build), WASM
linear memory grows by 6 pages (384 KiB), the build takes 5 ms once. On
the Mac the gadget call for `:k` to `:kiss` falls from about 80 ms to 3
to 7 ms; the search itself takes under 0.25 ms natively.

## Query

Leading and trailing `:` are removed (a selected cell puts
`:shortcode:` into the search field), then the text is split into words
with the rule above. A query without words (empty or only whitespace)
keeps today's browse (frecency or catalogue order, `browse`). There is no
matcher syntax any more: `^` and `!` are ordinary query words; `!` finds
the emoji whose words start with `!`.

An entry matches when **every** query word hits at least one word of the
entry, in any field:

- **prefix hit**: an indexed word starts with the query word (binary
  search for the range of words with that prefix);
- **in-word hit**: only for query words of at least `IN_WORD_MIN_CHARS`
  characters, an indexed word contains the query word not at its start
  (linear scan over the distinct words, 26 KB of text).

## Order

Each query word's best hit in an entry has a kind (whole word, the query
word equals the indexed word; prefix; in-word), a field (shortcode,
name, keyword) and the hit word's length. Entries are compared by one
key, first difference wins, no weights:

1. **exact shortcode**: the query's words, sorted, equal the sorted words
   of one of the entry's shortcodes (`heart` → ❤️ before 😍 `heart_eyes`,
   `fire` → 🔥, `face cat` → 🐱 `cat_face`);
2. sum of the kind ranks over the query words (whole word 0, prefix 1,
   in-word 2);
3. sum of the field ranks (shortcode 0, name 1, keyword 2);
4. frecency (today's `used_emoji` scores), higher first;
5. sum of the hit words' lengths, shorter first;
6. catalogue order.

Sums make the order independent of the order of the query words
(`grinning face` and `face grinning` give the same list).

**Frecency stays within a grade** (Jakob, asqr 247). Today the frecency
bonus is added to the match score, so a much-used emoji with a name hit
beats the exact shortcode (`tests.rs:538`
`a_used_emoji_rises_for_a_typed_query`: `grinning` with 😄 used puts 😄
before 😀). With the key above, 😀 stays first; this is a visible change
and goes into the CHANGELOG.

**Short query words** (Jakob, asqr 247). With the key above, two-letter
country codes (`flag_ro` gives the word `ro`, `St.` gives `st`) win as
whole words: `:st` shows nine flags before any star, `:ro` puts 🇷🇴
before 🚀, and 95 of 194 two-letter starts of other shortcodes put a flag
first. So for query words shorter than `IN_WORD_MIN_CHARS`,
whole word and prefix count as the same kind and the word length does
not count; such a word then orders by exact shortcode, field, frecency
and catalogue order, as today's tie-break does. That leaves 6 of the 95
(`de`, `eu`, `fr`, `ru`, `tr`, `un`, each a real shortcode). Jakob's
condition: only if this adds no more than 20 lines of code; otherwise it
is left out and reported. Test: `st` and `ro` show no flag first.

## What a cell shows

- Title: the shortcode of the entry that hits the most query words, then
  the best grade, the earliest on a tie; with no shortcode hit, the first
  shortcode. `grinning_face` shows `:grinning_face:`, not `:grinning:`.
- Highlights (UTF-16 offsets, as today) in the title `:<shortcode>:` and
  in the name: the union of the hit parts of all query words, sorted
  ascending without duplicates. The host refuses a tree whose offsets
  are not strictly ascending (`gadgets/ui-kit/src/primitives.rs:401`).
  Keyword hits light nothing (keywords are not shown).

## Examples (counted with `count.py`)

| query | expected |
|---|---|
| `kiss` | 21 emoji, all with a word starting "kiss" |
| `kss` | no emoji ("No emoji match") |
| `red heart` | 3 emoji: ❤️ and 🫀 first, then ❤️‍🔥 (in-word hit in the keyword "sacred") |
| `art` | 102 emoji: the 9 with a word starting "art" first, then 93 in-word hits such as "heart" |
| `heart` | ❤️ first |
| `face cat` | 🐱 first |
| `+1` | 👍 |
| `o'clock` | the 12 clock faces |
| `turkiye` | 🇹🇷 |
| `grinning_face` | 😀 with the title `:grinning_face:` |
| `:kissing_heart:` | 😘 first |
| `heart kissing` | 😘 first, title `:kissing_heart:`, highlights ascending |
| `k` | 114 emoji, prefix hits only |

## Measurements (must exist before merge)

- Native, release: old `find` against new for `:k`, `:ki`, `:kiss`,
  `:e`, `:smile`, `:heart`, `:red heart`; index build time; bytes the
  index holds (counting allocator).
- Mac, real WASM: the gadget call and text-to-tree per key with
  `tools/bench-view`, beside the baseline, once with a fresh profile and
  once with a profile holding frecency history (about 200 used emoji).
  `find` reads `used_emoji` on every key; if that read shows a cost, read
  it once in `open` instead. Linear memory pages and the WASM binary size
  before and after.

## Tests

- The examples above; the order rules (exact shortcode, whole word >
  prefix > in-word, shortcode > name > keyword, frecency, length);
  `smi` with 😃 used puts 😃 before 😄; `grinning face` and
  `face grinning` give the same order; highlights in title and name,
  ascending and without duplicates (`kiss kissing`); the query with
  colons; a query of only whitespace browses; a query word below
  `IN_WORD_MIN_CHARS` gives no in-word hits; the label
  `kiss: woman, man` makes `man` a whole-word hit.
- Rewritten to the new rules, not deleted: the tests in
  `gadgets/emoji-picker/src/tests.rs` that expect fuzzy hits, those that
  call `match_entries` or read its score (a word now hits within one
  field, there is no joined name-and-keywords match, e.g. "spread over
  name and keywords lights nothing"), the empty-query test (only the
  whitespace case stays; `^` and `!` are words), and
  `a_used_emoji_rises_for_a_typed_query` (`grinning` keeps 😀 first even
  with 😄 used).

## Docs and changelog

- `CHANGELOG.md`, `Changed`: the picker matches words and word starts,
  and parts of words from three characters, no longer scattered letters;
  it answers much faster; a much-used emoji no longer passes a better
  match.
- torchsnap-docs `next`: the Emoji Picker page describes how search
  works.

## Out of scope

Narrowing while typing; a shared index in `gadget-ui`; SQLite.
