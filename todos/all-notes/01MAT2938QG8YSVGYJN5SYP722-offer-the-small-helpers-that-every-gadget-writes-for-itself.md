---
title: "Offer the small helpers that every gadget writes for itself"
kind: improvement
component: gadget-sdk
status: needs-discussion
impact: low
origin: review
tags: [cleanup, simplification, api-design]
---
# Offer the small helpers that every gadget writes for itself

From the cleanup review of 2026-12-26. Two reviewers found the text and padding helpers independently, one found the log helper. Read in the code, not tried. Three functions stand in several gadgets as near copies. This adds to the UI kit and to the SDK's `testing` module. No WIT change, and nothing breaks.

## What is repeated

- **Text.** `fn text(content, size, weight, color)` is the same in the calculator and in the dictionary (`ui/parts.rs`). The calendar has it with one line at most, hello-world with a size only.
- **Padding.** A function that gives left and right one value and top and bottom another: `inset` in the calculator, `padding` in the calendar and in the dictionary, two literals in hello-world. `Edges` in `gadgets/ui-kit/src/size.rs` has `all` and `sides` but not this.
- **Log messages of one level.** `records_at(level)` stands word for word in the tests of the template, Bangs and ZeroTier. The calculator and awake have variants, and four more tests count records of a level by hand. Four of these compare `level as u8`, though `Level` implements `PartialEq`.

## Target

```rust
Edges::symmetric(x, y)                        // ui-kit
ui::text(content, size, weight, color)        // ui-kit
Fakes::take_messages(level) -> Vec<String>    // gadget-sdk, testing
```

## To decide

- **Add all three.** Price: three public names that version 1.0 would promise, and short mentions in the docs.
- **Add `Edges::symmetric` and `take_messages` only.** `ui::text` with four arguments in a row is the weakest of the three, and a gadget that wants a line limit needs `TextProps` anyway.
- **Leave it.**

Recommendation: the second. Both functions have one obvious meaning, while each gadget wants a slightly different text.

## Watch out

- `gadgets/gadget-ui/src/surface_tests.rs` lists what `ui` exports.
- `take_logs` empties the list. Say in the docs whether `take_messages` drops the records of other levels too; the copies do.
- Do not add a `row` helper. The calendar's `flex` and the dictionary's `flex_row` differ in wrapping.

## Tests

The gadgets' tree tests stay as they are and show that the trees did not change.

Effort: small.
