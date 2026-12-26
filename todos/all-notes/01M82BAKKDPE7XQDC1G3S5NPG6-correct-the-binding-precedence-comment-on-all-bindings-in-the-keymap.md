---
title: "Correct the binding precedence comment on all_bindings in the keymap"
kind: chore
component: ui
impact: low
origin: discussion
tags: [gpui-rewrite]
---
# Correct the binding precedence comment on all_bindings in the keymap

The doc comment on `all_bindings` (`crates/torchsnap-app/src/keymap.rs`)
says: "Of two bindings with the same keystroke at the same context depth,
the one installed later wins, so window keys come after the global ones."
The first half is GPUI's rule. The second half suggests that a window key
can override a global one by coming later, which it cannot, because GPUI
treats a binding without a context as the deepest. Nothing misbehaves
today, but the comment invites a window binding that would silently lose.
Found on 2026-11-22 in a GPUI learning session.

## What GPUI does (read in zed `2ef6b6b4`)

- `crates/gpui/src/keymap.rs:147-157` (doc comment of `bindings_for_input`): bindings are ordered by the depth
  of the context they match first; "Bindings with no context are
  treated as the same as the deepest context". Only at equal depth does
  the later binding win.
- `binding_enabled` (`keymap.rs:274-280`) returns `contexts.len()`, the
  deepest depth, for a binding without a context.
- The app's global keys (`app_keys()`: Quit,
  CloseWindow, Minimize, OpenSettings, HideApp, HideOthers) are bound
  with `None`. A later window binding for the same keystroke with a
  context such as `"Launcher"` therefore loses to the earlier global
  one whenever its context is not the deepest on the focus path, for
  example while a `TextField` inside the window has focus.
- Checked on 2026-11-20 with a probe test (`later_shallow_binding_against_earlier_context_free`) in a GPUI learning session: the earlier context-free binding wins.

No window rebinds an app key today (comparison of 2026-11-22), so
there is no bug to fix, only the comment.

## Scope

Say in the comment that a binding without a context counts as the
deepest, so window keys cannot override a global key by coming later. If
a window ever needs to override a global key, the global binding needs a
context or the window binding must be reached at the deepest depth.

## Done when

- The comment on `all_bindings` states GPUI's rule as above.
