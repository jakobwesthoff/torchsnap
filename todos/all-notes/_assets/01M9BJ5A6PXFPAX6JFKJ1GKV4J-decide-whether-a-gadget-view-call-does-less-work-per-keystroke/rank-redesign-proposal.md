# Splitting search from display in the gadget matcher (proposal, 2026-12-08)

Written by a Plan agent (read-only), saved by the lead. Marks: [code
path:line] read on main at 6721e169d; [judgement] the agent's view.
Assumes branch `clean-line-fast` landed (ASCII fast path, no `MatchText` in
`rank`). Lead checked: types.rs:336-348, gadget-host lib.rs:2440-2470,
filter.rs:245-280.

## 1. Where title, subtitle and keywords come from

- `CatalogEntry { id, title, subtitle, icon, keywords, actions }` came with
  the first search commit ccf2f7061 (2026-03-25), unchanged
  [code crates/torchsnap-host-api/src/commands/types.rs:338-348]. Keywords:
  "Additional match targets beyond the title ... used for scoring but their
  match positions are not highlighted".
- In a row: title is the line the user reads (the only one highlighted by
  the host), subtitle the muted second line, keywords invisible aliases (Quit:
  "exit", "close" [crates/torchsnap-builtin-gadgets/src/commands.rs:70];
  Restart: "restart", "reboot" [.../macos_commands/power.rs:115]).
- Host catalog: matches the cleaned title alone (with highlights); if that
  fails, "title keywords" joined (no highlights); never the subtitle
  [crates/torchsnap-gadget-host/src/lib.rs:2449-2466; ADR 0008:34-36].
- Gadget side: `filter.rs` began in 40d361c1f as the filter of a "matcher
  list" (ADR 0005:116-119), copied the row's three texts and added the
  subtitle as a second field matched alone and highlighted
  [filter.rs:247-277]. `rank` (b35bc98e4) reused it for search rows; the
  emoji picker moved onto it in 5a3d43546.
- "Scores on the scale of the catalog's" holds only partly: same nucleo
  config [filter.rs:138-140 vs lib.rs:2433-2436], but the gadget also scores
  the subtitle and joins it into the fallback; the host does not.
- No caller uses all three: calculator title+subtitle
  [gadgets/calculator/src/lib.rs:627-635]; zerotier title
  [gadgets/zerotier/src/query.rs:176-178]; petnames title
  [gadgets/hello-world/src/petnames.rs:155-160]; emoji pass 1 is one fake
  row per shortcode (2900), keyed by its index as a string and parsed back
  [gadgets/emoji-picker/src/lib.rs:249-283, 315-319]; pass 2 puts the name in
  the title and the tags in keywords (:291-298), then moves the name's
  highlights from title to subtitle, since the caption shows it second
  (:307, :667).
- Verdict [judgement]: title and subtitle are display slots, not search
  concepts. A search needs texts matched each on its own (any number, each
  maybe lit later) and keywords matched only in the joined text.

## 2. API (`gadgets/gadget-ui/src/matcher.rs`, replaces `filter.rs`)

```rust
/// The launcher's matcher for one query: nucleo with the catalog's configuration.
pub struct Matcher { /* Pattern, nucleo Matcher, buffers */ }
impl Matcher {
    pub fn new(query: &str) -> Matcher;      // once per keystroke or RowSource build call
    pub fn is_blank(&self) -> bool;          // no atoms: spaces, a lone `^` or `!`
    /// Each of `texts` alone, best score wins; if none holds every word, texts and
    /// keywords joined once more. Blank query: Some(0). Reads borrowed raw text.
    pub fn score(&mut self, texts: &[&str], keywords: &[String]) -> Option<u32>;
    /// UTF-16 offsets of the query in `shown`, the exact string drawn; empty when
    /// `shown` alone does not match.
    pub fn highlights(&mut self, shown: &str) -> Vec<u32>;
}
```

Callers sort stably by `Reverse(score)`. `highlight::chars`/`range` stay
(bangs, dictionary use `range`).

## 3. Highlights

Score the raw text, highlight the shown text: `highlights` runs
`Pattern::indices` again on the exact drawn string (a `Line`, a `Block`,
`:code:`), so offsets are right by construction, no raw-to-clean mapping.
Same rule as today: a text lights only when it matches alone. Cost: one
`indices` per drawn text of a built row. Rejected: mapping raw offsets to
cleaned (needs position-reporting cleaning, grapheme regrouping, the 256
cut); cleaning every candidate (today's cost: 66.5 ms at `:k`, 6.7 with the
fast path, 1.7 with borrowed strings). Score may differ from today only for
text cleaning changes (control/bidi/invisible chars, >8 combining marks,
>256 graphemes): order can move, highlights stay correct. `Matcher` holds
nucleo's slab (~135 KB): one per keystroke or build call, never per row.

## 4. Fate of today's items

| Item | Fate |
|---|---|
| `rank` | removed; callers loop over `Matcher::score` and sort |
| `filter_list`, `filter_items`, `Filtered*` | removed |
| `MatchFields`, `Fields` | removed; `score(texts, keywords)` |
| `MatchText`, `Scratch` | gone / into `Matcher` |
| `Scored` | stays (search answer row, `QueryResponse::results`) |
| `Item::keywords` | stays (published catalogs, matched by the host) |

Sections: only `filter_tests.rs` uses them; a sectioned view scores per
range. `no_matches()` becomes a caller check.

## 5. Callers

- Emoji picker: one loop over entries; best `score(&[code], &[])` over its
  shortcodes plus `SHORTCODE_SCORE_BONUS`, else `score(&[&label], &tags)`.
  `Found` keeps `{index, shortcode}`; `PickerView` keeps the query and the
  caption lights `:code:` and the label with a fresh `Matcher`.
- Zerotier: score the names, sort; light `Line::sanitized(&name)` when built.
- Petnames: score 50 000 borrowed names, sort, top 20, light only those.
- Calculator: `score(&[&expression, &result], &[])`; the `RowSource` closure
  lights its two lines with its own `Matcher`.

## 6. Host

No production change; WIT untouched (`released-api` unchanged; a source
break in the Rust SDK only, ADR 0026:72). Tests: fixtures `rank-gadget`,
`collection-gadget` move to `ui::Matcher`; `matcher_name_section.rs:42`
looks for the mangled `12filter_items`.

## 7. Risks and omissions

- Order for unclean text can shift slightly.
- Emoji name highlight: today lit only on pass-2 hits; new: also when a
  shortcode matched and the name matches alone. Jakob decides.
- Negative-only queries (`!foo`) in the picker show matches at score 0
  instead of the browse view.
- A longer shown text can light letters the matched text did not (zerotier
  suffix); callers light the part they matched and shift.
- Docs: `docs/api/gadget-development.md:1196-1200`,
  `gadgets/gadget-ui/README.md:69`, torchsnap-docs `views.mdx:297-343`
  (next), CHANGELOG Changed/Removed.
- Left out: a `Hit` type or `rank` helper, traits/generics/sections, a
  thread-local matcher, aligning the host's catalog rule, the word index,
  caching cleaned texts.

## Revision after asqr 253 (Jakob: filter/sort hard to read; why keywords separate)

- `Matcher::rank(&self, items, |item| score) -> Vec<Hit { index, score }>`:
  the SDK filters, sorts stably, returns indices best first. `&self`
  methods, scratch behind a `Mutex` (RowSource closures are Send + Sync, so
  no RefCell), one Matcher per query serves rank, score and highlights.
- Keywords: with highlighting separate, their only remaining effect is
  ranking: a text alone gets nucleo's prefix bonus (up to 16, score.rs:9-12),
  a keyword only inside the joined text loses it, so keyword hits rank below
  shown-text hits, as in the host catalog (gadget-host lib.rs:2458-2466).
  Only the emoji picker passes keywords, and it is a prefix view never mixed
  with catalog results (ADR 0008).
- Alternative A: one kind, `score(texts: &[impl AsRef<str>])`; emoji keeps
  `words` (label then tags) built once; tag hits rank like name hits; about
  1 ms more per key (estimate).
- Alternative B: `score(shown)` plus `score_with_keywords(shown, keywords)`;
  order as today.
- Emoji name lights whenever it matches alone (Jakob 253: today's behaviour
  is a bug).
