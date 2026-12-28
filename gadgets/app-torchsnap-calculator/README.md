# app-torchsnap-calculator

Evaluates math expressions in the launcher and keeps a history.

## What it does

Math typed without a prefix, such as `2+2`, shows the value above the
results. Enter and Cmd+C copy it. Typing `=` opens the calculator view:
the current result is the first row of the history list, which the view
narrows to the calculations that match what follows `=`, the matches
marked. An expression without a value shows why above the list. A
history row's secondary action opens an entry view on top of it, with
the result in the card of the inline view and its facts below. History
is stored in the gadget's SQL database, and a timer deletes
rows older than the `retention_days` setting.

## What it uses

- Entry point: `src/lib.rs`, with the evaluator in `src/eval.rs`, the
  history in `src/history.rs` and both views in `src/view.rs`.
  `define_gadget!(CalculatorGadget, views: [CalcView, EntryView])`
  exports the gadget and its two views. The expressions are evaluated
  with `evalexpr`.
- Permissions in `manifest.toml`: `clipboard` and `inline-view`.
- Settings: `heuristic_enabled`, `history_enabled` and `retention_days`,
  shown on the settings page.
- Storage and timer: `[storage.sql]` and the `retention-cleanup` timer
  of `Gadget::subscriptions`, which fires every 30 minutes.
- Tests: `src/tests.rs`.
- [Calculator](https://docs.torchsnap.app/start/gadgets/calculator/) on
  the docs site describes the gadget for its users.
