---
title: "Correct the binding precedence comment on all_bindings in the keymap"
kind: chore
component: ui
impact: low
origin: discussion
tags: [gpui-rewrite]
---
# Correct the binding precedence comment on all_bindings in the keymap

Found on 2026-11-22 while comparing the rewrite with GPUI in a GPUI
learning session. The doc comment on `all_bindings`
(`crates/torchsnap-app/src/keymap.rs`, lines 99-102 at `29c0d920`) says: "A binding installed
later wins over an earlier one with the same keystroke, so window keys
come after the global ones." That holds only between bindings at the
same context depth. Nothing misbehaves today, but the comment invites a
window binding that would silently lose.

## What GPUI does at the pin (zed `2ef6b6b4`, the same rule at `faf8f0b6`)

- `crates/gpui/src/keymap.rs:147-157` (doc comment of `bindings_for_input`): bindings are ordered by the depth
  of the context they match first; "Bindings with no context are
  treated as the same as the deepest context". Only at equal depth does
  the later binding win.
- `binding_enabled` (`keymap.rs:274-280`) returns `contexts.len()`, the
  deepest depth, for a binding without a context.
- The app's global keys (`app_bindings`, `keymap.rs:32-41`: Quit,
  CloseWindow, Minimize, OpenSettings, HideApp, HideOthers) are bound
  with `None`. A later window binding for the same keystroke with a
  context such as `"Launcher"` therefore loses to the earlier global
  one whenever its context is not the deepest on the focus path, for
  example while a `TextField` inside the window has focus.
- Checked with a probe in the learning session
  (`~/playground/2026_11_20_gpui-learning-session/research/probes/keys-probe.rs`,
  test `later_shallow_binding_against_earlier_context_free`): the
  earlier context-free binding wins.

No window rebinds an app key today (comparison of 2026-11-22), so
there is no bug to fix, only the comment.

## Scope

Rewrite the comment to say what the order buys: among bindings that
match at the same depth, the later one wins; a binding without a
context counts as the deepest, so window keys cannot override a global
key by coming later. If a window ever needs to override a global key,
the global binding needs a context or the window binding must be
reached at the deepest depth.

## Done when

- The comment on `all_bindings` states GPUI's rule as above.
