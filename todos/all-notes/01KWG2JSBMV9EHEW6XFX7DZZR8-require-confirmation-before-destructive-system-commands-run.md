---
title: "Require confirmation before destructive system commands run"
kind: bug
component: gadgets
status: needs-discussion
impact: high
tags: [macos]
---

# Require confirmation before destructive system commands run

Restart, Shut Down, Log Out and Empty Trash in the system-commands gadget run as soon as the user presses Enter on the entry, with no confirmation step. A mistyped Enter can empty the Trash irreversibly or end the session. The trait has an unused confirmation hook that should be wired in or removed. The gadget API plan designs a host confirmation for destructive actions in step U4 (decision Q25), so the open question is whether these native catalog entries use it.

## Problem

Restart, Shut Down, Log Out (`crates/torchsnap-core/src/gadgets/system_commands/macos_commands/power.rs`) and Empty Trash (`EmptyTrash` in `macos_commands/utilities.rs`, `tell application "Finder" to empty trash`) execute immediately when the user presses Enter. Empty Trash permanently deletes data; the power commands end the session.

The `SystemCommand` trait already has the hook (`crates/torchsnap-core/src/gadgets/system_commands/mod.rs`):

```rust
/// Whether the command requires user confirmation before executing.
/// Deferred — always returns false for now.
#[allow(dead_code)]
fn needs_confirmation(&self) -> bool {
    false
}
```

It is never called and no command overrides it; `Search::execute` of `SystemCommandsGadget` dispatches straight to `cmd.execute()`.

A fuzzy launcher makes accidental triggers realistic: Enter on the wrong top result is a one-keystroke mistake. Read in the code on 2026-11-20 (base `93d8336a`), not reproduced.

## Impact

One mistyped Enter can empty the Trash (irreversible) or log the user out (losing unsaved state in apps that do not handle the System Events logout gracefully).

## The planned host confirmation

Step U4 brings a host-drawn confirmation for actions a gadget flags destructive (`Action::labeled(..).destructive()` in the model crate; architecture section 9.6 in the logbook's `plans/gadget-ui2/architecture.md`, decision Q25): the host names the action's label and the stop's title, Enter confirms, Escape cancels, and the action reaches the gadget only after the confirmation. As designed it is a host overlay in the well of a launcher view. The system commands are native catalog entries (`CatalogEntry<RunCommand>` with `EntryActions`), not view items.

## Question for Jakob

Should the destructive system commands use U4's host confirmation (which then has to cover result rows and native catalog entries, for example through a destructive flag on `EntryActions`' action), or get no confirmation, in which case the dead `needs_confirmation` hook is removed?

## Suggested fix once decided

Flag Empty Trash, Restart, Shut Down and Log Out as destructive (replacing `needs_confirmation`), and test that Enter on each asks first and Escape runs nothing. If confirmation is rejected, delete `needs_confirmation`.

## Relations

- Depends on: [Add launcher views with lists driven by gadget sessions](01M7V7QKZ85R1RE17W56QA63AQ-add-launcher-views-with-lists-driven-by-gadget-sessions.md)
