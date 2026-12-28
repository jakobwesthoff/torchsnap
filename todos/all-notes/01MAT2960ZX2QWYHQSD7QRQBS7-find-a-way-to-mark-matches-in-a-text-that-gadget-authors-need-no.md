---
title: "Find a way to mark matches in a text that gadget authors need no offsets for"
kind: improvement
component: gadget-host
status: needs-discussion
origin: review
tags: [cleanup, api-design]
---
# Find a way to mark matches in a text that gadget authors need no offsets for

A gadget marks the matched characters of a text with a list of UTF-16 offsets. The cleanup review of 2026-12-26 asked whether bytes would be the better unit. Jakob declined that swap on 2026-12-27 and asked for something more general instead.

## Decisions

- 2026-12-27: no plain change from UTF-16 to bytes. What is wanted is a form in the sense of the gadget API: flexible, easy to use for gadget authors, and something the host can map to whatever it needs inside. Whether offsets of any unit are the right form is open, and it is not clear that bytes would be right.

## Today

- The wire carries `highlights`, `title_highlights` and `subtitle_highlights`: strictly ascending UTF-16 code unit offsets, one per unit of each highlighted character. ADR 0050 describes them as the positions the host scores with. The unit was chosen for JavaScript string indexing, which is gone.
- `Matcher::highlights(shown)` in `gadgets/gadget-ui` answers the offsets for the exact string a row draws. A gadget that marks something else uses `highlight::chars` or `highlight::range`, or counts itself.
- An author can pass offsets that belong to another text, such as the uncleaned title. The encoder drops offsets outside the text, the host refuses others as a bad value, and offsets that fit by chance mark the wrong characters.
- `highlight_ranges` in `crates/torchsnap-ui/src/primitive/text.rs` turns the offsets into the byte ranges GPUI takes.

## Options, not compared in depth yet

1. **Marked pieces of text.** A text is either a plain string or a list of pieces, each with a flag whether it is marked. There is no unit, no offset can be wrong, and a gadget in any language can build it. Open: how the plain text is read back for accessibility, search and the title's length limit, and what it costs for long lists.

   ```json
   {"title": [{"text": "Fire", "marked": true}, {"text": "fox"}]}
   ```

2. **Offsets on the wire, hidden by a type.** The SDK gets an opaque `Highlights` value that only the matcher and helpers for a range or for characters can make, bound to the text it was made for. The unit is then a detail of the wire. Authors in other languages than Rust still meet it.
3. **Ranges instead of single offsets**, in one documented unit. Shorter on the wire and closer to what the renderer takes. The question of the unit stays: bytes suit Rust, UTF-16 suits JavaScript, and characters suit neither renderer directly.

A first impression, not a decision: option 1 fits the wish best, since it needs no unit at all.

## To find out before the decision

- What gadgets mark today and how they come to it (search every use of `highlight` in `gadgets/`), and what a gadget outside Rust would need.
- Whether a mark should say more than "matched" one day, such as a style. Nothing needs that today.
- The size and speed of option 1 for a long list, measured.
- What the text field, copying and screen readers take from a text in pieces.

A change needs a new version of the gadget API with a rebuild of all gadgets, an ADR that amends ADR 0050, `docs/spec/gadget-ui.md`, `CHANGELOG.md`, and in torchsnap-docs `development/search.mdx`, `development/ui-kit/text.mdx` and `collections.mdx`. The tree travels as JSON, so the check of the released API copy does not notice the change, and the version has to be raised by hand. The text field keeps its UTF-16 code, which the platform's text services require.

Effort: medium.

## Relations

- Relates to: [Remove the match position conversion that no caller uses](01MAT294TGCGV83JJP80SS6FAZ-remove-the-match-position-conversion-that-no-caller-uses.md)
