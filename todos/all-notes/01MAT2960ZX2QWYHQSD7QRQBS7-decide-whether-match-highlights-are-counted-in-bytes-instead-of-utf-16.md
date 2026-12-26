---
title: "Decide whether match highlights are counted in bytes instead of UTF-16 units"
kind: refactor
component: gadget-host
status: needs-discussion
impact: low
horizon: someday
origin: review
tags: [cleanup, api-design]
---
# Decide whether match highlights are counted in bytes instead of UTF-16 units

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code, not tried.

## Changes a decision

ADR 0050 keeps highlights as "the UTF-16 positions the host scores with". UTF-16 was chosen for JavaScript string indexing, which is gone. Today a gadget's matcher turns positions into UTF-16 offsets, two checks count the text in UTF-16, and `highlight_ranges` in `torchsnap-ui` walks the text to turn them back into the byte ranges GPUI takes. An amending ADR would say that highlights are ascending byte offsets on character boundaries.

## What would change

- `gadgets/gadget-ui`: `highlight.rs` (`chars`, `range`), `Matcher::highlights`, `within` in `item.rs` and the field docs.
- `gadgets/ui-kit`: the check and doc of `TextProps::highlights`, the docs of `ListEntry`.
- `gadgets/gadget-ui-host`: `offsets` in `rows.rs`, the docs in `valid_rows.rs`, the corpus where it holds highlights. Both checks then ask "on a character boundary and inside the text".
- Host and app: `highlight_ranges` in `torchsnap-ui/src/primitive/text.rs`, the type `Utf16Positions`, the docs of the port and row fields, the test fakes and screenshot scenes that count UTF-16 themselves (`mock_launcher.rs`, `screenshots/dictionary.rs`, `docs_gallery/collections.rs`).
- Gadget API: the tree travels as JSON, so the WIT files do not change and the released copy check does not see the change (ADR 0050). A gadget built before would be accepted and highlight the wrong characters. Both WIT packages need a new minor by hand, every manifest a new `api`, and every gadget a rebuild. Gadgets that use the helpers need no source change.
- Docs: `docs/spec/gadget-ui.md`, `CHANGELOG.md`, and in torchsnap-docs `development/search.mdx`, `development/ui-kit/text.mdx` and `collections.mdx`.

The text field keeps its UTF-16 code, which the platform's text services require.

## To decide

1. Change it together with a gadget API cut that happens for another reason.
2. Change it now with its own cut.
3. Keep UTF-16 and only fix the comments.

Recommendation: 1, and 3 until then. The dead conversion in `torchsnap-base` can go without any of this, which leaves perhaps 50 lines and one unit to gain. That does not pay for a cut on its own.

Effort: medium.

## Relations

- Relates to: [Remove the match position conversion that no caller uses](01MAT294TGCGV83JJP80SS6FAZ-remove-the-match-position-conversion-that-no-caller-uses.md)

## Revisit when

The gadget API gets a new version for another reason.
