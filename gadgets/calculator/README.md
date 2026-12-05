# calculator

Evaluates math expressions in the launcher and keeps a history.

## What it does

Math typed without a prefix, such as `2+2`, shows the value above the
results. Enter and Cmd+C copy it. Typing `=` opens the calculator view,
which shows the current result above the history list. A history row's
secondary action opens an entry view on top of it. History is stored in
the gadget's SQL database, and a scheduled task deletes rows older than
the `retentionDays` setting.

## What it uses

- Entry point: `src/lib.rs`. `define_gadget!(CalculatorPlugin, views:
  [CalcView, EntryView])` exports the gadget and its two views. The
  expressions are evaluated with `evalexpr`.
- Permissions in `manifest.toml`: `clipboard` and `inline-view`.
- Settings: `heuristicEnabled`, `historyEnabled` and `retentionDays`,
  shown on the settings page.
- Storage and schedule: `[storage.sql]` and the `retention-cleanup`
  schedule, which runs every 30 minutes.
- Tests: `src/tests.rs`.
- `docs/api/gadget-development.md` walks through this gadget under
  "Worked example: the `calculator` gadget".
