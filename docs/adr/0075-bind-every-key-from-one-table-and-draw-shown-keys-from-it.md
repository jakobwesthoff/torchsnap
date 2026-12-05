# 75. Bind every key from one table and draw shown keys from it

Date: 2026-11-15

## Status

Accepted

Amends [55. Dispatch entry actions through gadget commands in fixed slots](0055-dispatch-entry-actions-through-gadget-commands-in-fixed-slots.md)

Amends [10. Use keyboard-first interaction model with frecency ranking](0010-use-keyboard-first-interaction-model-with-frecency-ranking.md)

Amended by [104. Install the console and text-field keys from the key table](0104-install-the-console-and-text-field-keys-from-the-key-table.md)

## Context

Keys appear in two places: the key map that binds them and the UI that
shows them (the tray menu, the launcher footer, tooltips). When both
spell a key separately, they drift apart.

## Decision

`keymap.rs` installs every binding from `bindings()` functions: its own
`app_bindings()` for the keys of every window (Cmd+Q, Cmd+W, Cmd+M,
Cmd+,) and one `bindings()` per window module. The keystrokes of the
`app` keys are constants of that module, and UI that shows one derives
its label from the constant (`keymap::accelerator` for the tray menu).

The `app` actions (Quit, CloseWindow, Minimize, OpenSettings,
OpenConsole, CheckForUpdates) are global actions registered by
`actions::init`. Cmd+W dismisses the launcher through its control and
otherwise closes the active window through `registry::close`.

Tests of the table check that every binding parses, that no two
bindings share a keystroke and a context, and that every binding has a
handler. The launcher keeps its five readline keys (Ctrl+A, Ctrl+E,
Ctrl+U, Ctrl+K, Ctrl+W) in the search input.

The launcher's slot keys come from `slots::slot_key`, which binds them
and draws the footer's key caps (ADR 55). The result list follows the
pointer only when it moved to another row, and a key press that moved
the selection stays in force until then (`HoverGate`, ADR 10).

## Consequences

A window that adds keys exports a `bindings()` function and the table
lists it. User-editable keymaps are not part of this decision.
