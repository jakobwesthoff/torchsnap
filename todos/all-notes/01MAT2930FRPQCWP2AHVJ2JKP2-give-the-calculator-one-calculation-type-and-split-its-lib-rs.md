---
title: "Give the calculator one `Calculation` type and split its `lib.rs`"
kind: refactor
component: gadgets
origin: review
tags: [cleanup, simplification]
---
# Give the calculator one `Calculation` type and split its `lib.rs`

From the cleanup review of 2026-12-26: two reviewers looked at the calculator, one found the repeated type and the long file, the other the copied settings. Read in the code, not tried. Changes only the gadget.

## What is there now

`gadgets/app-torchsnap-calculator/src/lib.rs` has 1,200 lines.

- **One thing in five shapes.** An expression with its result and result type appears as `Command::Copy`, `CalcMsg::Copy`, `CopyPayload`, `EvalResult` and `HistoryRow`. Functions such as `calc_copy`, `copy_from_view` and `copy_payload` turn one into the next.
- **The result type is a string.** It is `"number"` or `"boolean"`, a `String` in some places and a `&'static str` in others.
- **Settings are kept three times.** The manifest has the defaults, `start` repeats them and reads them into three fields, and `apply_setting` updates the fields by key and type. `settings::get_or` is a synchronous host call that can run where the value is needed. The calendar gadget does that.
- **The history is in two places.** Two sections of the file carry the banner "History storage", and cleanup, clear and count sit apart from read and write.

## Target

```rust
enum ResultKind { Number, Boolean }

struct Calculation {
    expression: String,
    result: String,
    kind: ResultKind,
}
```

Both message enums carry `Copy(Calculation)`, and `HistoryRow` holds a `Calculation` next to its id and time. Settings are read at their use: `settings::get_or("history_enabled", true)`. The three fields and `apply_setting` go.

Then split by the banners into `eval.rs`, `history.rs`, `view.rs` and `lib.rs`. Do the types first and the move in a commit of its own, so that the move is a pure move.

## Watch out

- The history table stores `number` and `boolean` as text, and everything else reads as a number. `ResultKind` must keep both.
- The bug fixes for the exponent and for the list of recognised functions touch the same file. Start after they have landed.
- `query` has an arm for a matched prefix that cannot run, as the gadget declares no prefix: `=` belongs to the view. The arm can go together with the test `a_search_behind_any_prefix_takes_no_part`.
- Several tests deliver `GadgetEvent::SettingChanged` without storing the value. They need `Fakes::set_setting` as well. The host stores a value before it sends the event, so the tests then match the host more closely.
- A stored value of the wrong type will read as the default. ADR 0015 says the same for the settings page.
- Each keystroke then costs one more host call for `heuristic_enabled`. I did not measure it.

## Tests

`tests.rs` covers copying, the history, retention and both views. The tests that spell out `Command::Copy { .. }`, `CopyPayload` or `result_kind` change their form, not what they expect.

## Against it

The split makes older history harder to follow, and the file works. The type is worth it even without the split.

Effort: medium.

## Relations

- Relates to: [Log calculator history rows that are dropped](01M4HJWSSS482DHXXJ809K0J4X-log-calculator-history-rows-that-are-dropped.md), which changes the same row reading; do them together
- Relates to: [Let SQL transactions lend the `SqlHandle` and return `Row` from every query](01MAT292G5SQQPWD7D1VSV1NEP-let-sql-transactions-lend-the-sqlhandle-and-return-row-from-every-query.md), which would replace the matching on `SqlValue` in the history
