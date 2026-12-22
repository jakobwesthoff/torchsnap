---
title: "Count only the text a frame lays out toward the tree text cap instead of every string of every props type"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, performance]
---
# Count only the text a frame lays out toward the tree text cap instead of every string of every props type

A tree's strings may hold 512 KiB together (`Caps::tree_text_bytes`), because "every frame lays out all the text a tree shows". To count them, the host check takes every props type apart field by field in a 150-line function, so that a string field added later fails to compile until someone decides how it counts. Most of what it counts is never laid out: keys, commands, image keys, icon names, accessibility labels. Counting the two things a frame does lay out, the text of `text` nodes and the source of `markdown` nodes, plus section titles, is a dozen lines, and the strings left out are bounded by other caps.

## Finding

- `gadgets/gadget-ui-host/src/primitive_check.rs`, `own_text_bytes` (from line 526): an exhaustive destructuring of all twelve props types with `field: _` for every field that is no string, plus `actions_text_bytes` and `icon_text_bytes` (from line 683). The doc gives the reason: "The props are taken apart field by field, so a string field a primitive gains later fails to compile here until it counts."
- The cap's reason is layout time, measured: `report.rs`, around line 34 ("a frame of 512 KiB took 7.4 ms as wrapped code and 9.1 ms as text nodes of 1 KiB").
- What is counted and not laid out: every node's key, an actionable's label and its commands (up to six of 4 KiB each), an overlay's label and dismiss command, an image's source and alt text, an icon's value (a `data:` URL can be long) and label, a tabgroup's `initial`, a list's label.
- What bounds those without this count: a key is at most 128 bytes (`key_bytes`), a line at most 256 graphemes, a command at most 4 KiB (`action_payload`), the tree at most 2 000 nodes, and the whole JSON at most 16 MiB (`json_bytes`), which is the memory bound.
- The rows have a twin with the same aim: `Tally` in `rows.rs` (from line 41).

## Why it is worth less than it costs

The function protects against "a new string field is not counted". For a field that is laid out, that matters; there are three such fields in the whole kit. For the rest, the count mixes two purposes (layout time and memory), and memory already has its own cap. The cost is 150 lines that every change to any props type has to touch, also for a new bool, and a cap whose meaning ("all strings") is harder to explain to an author than "the text you show".

## Proposal

`own_text_bytes` returns `text.len()` for a `text`, `source.len()` for a `markdown`, the section titles for a list, and 0 otherwise, with a `_ => 0` arm. The spec's sentence becomes "the texts and markdown sources of one tree hold at most 512 KiB together". An inline view's title stays counted in `from_wire`.

What it loses: a tree can carry more bytes in commands, labels and `data:` icons than before without tripping this cap, up to what the node cap and the 16 MiB JSON cap allow (2 000 actionables with six 4 KiB commands are 48 MiB and so already impossible under the JSON cap). A new laid-out string field must be added to the function by hand; a test that builds a tree with every text-bearing primitive at the cap can pin that.

## Effort and risk

Small. Check the tests that pin `TooMuchText` with keys or commands, the spec's "Wire format" paragraph and https://docs.torchsnap.app/development/gadget-ui/#limits.

## To assess

- Should a `time` or a list entry's subtitle count? They are laid out but short and bounded by `Line`.
- Do the rows' `Tally` and this function share one helper afterwards?

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds. Add the test the todo names (a tree with every text-bearing primitive at the cap) so a new laid-out field is not missed. Count `time` and list subtitles as laid-out text if they are drawn; they are short anyway.
