---
title: "Ask for a user action before a gadget opens a link or writes the clipboard"
kind: feature
component: gadget-host
impact: high
origin: review
tags: [security, capabilities, gpui-rewrite, api-design]
---
# Ask for a user action before a gadget opens a link or writes the clipboard

A gadget with `[permissions.opener] schemes = ["https"]` and a 50 ms timer
can open 20 browser tabs a second, or overwrite the clipboard 20 times a
second, with nobody pressing a key (API review OA8, J10). This item makes
`open-url`, `open-path`, `reveal-path` and `clipboard.write-text` need a
recent user action. It must land before the gadget API is declared 1.0.

## Decisions

- J10 (a), Jakob, 2026-11-21: the four calls need a user activation;
  inherited activations count, as for dismiss. Without one the call is
  refused as `permission-denied` with a warning.
- Window, Jakob, 2026-11-23: 30 seconds from the key press, also for
  requests that the action started. This window is the activation check's
  own, not the 30-minute lifetime of a key press's stamp (`UserStamp::LIFETIME`,
  commit 3291289c) that show-message and dismiss use.
- Lead, U7 plan T6 (2026-11-23): enforcement is its own item, not part of
  the U7 lockstep. U7 (gadget API 0.11) already ships the WIT shape:
  `clipboard-error` has `permission-denied(string)`, reserved for this rule,
  and `opener-error` has `permission-denied`, so this item needs no WIT
  change.

## What to build (U7 plan item H)

- Host, `crates/torchsnap-gadget-runtime/src/runtime/host/opener.rs`
  (`open_url`, `open_path`, `reveal_path`) and `crates/torchsnap-gadget-runtime/src/runtime/host/clipboard.rs`
  (`write_text`): refuse with `permission-denied("needs a user action")`
  and a warn record unless the running call carries a user stamp no older
  than the activation window. Inherited stamps count from the key press.
- One constant for the window (30 s), next to the stamp's lifetime.

## Tests

Test first, each red before its hunk: per call, a timer-driven call is
refused and an action-driven one passes; an inherited stamp past the
window is refused; one just inside it passes.

## Sweep

Check every bundled gadget for opens or copies outside an action (a timer,
a task, a background call) and log the result; such a call stops working
with this item.
