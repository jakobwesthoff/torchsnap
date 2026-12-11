# 80. Bind the Linux keys and name keys in the labels of the system they are bound for

Date: 2026-12-11

## Status

Accepted

Amends [76. Keep keys in key tables with a column per system](0076-keep-keys-in-key-tables-with-a-column-per-system.md)

## Context

Under ADR 76 the key tables have a Linux column, but no row had a Linux
key of its own. On Linux the app bound only the rows written with
`all()`. The keys the launcher and the console make at run time from a
`Combo` bound the macOS keystroke on every system, and every key cap
and spoken key name used the macOS glyphs and words.

## Decision

### Keys

The rows that get a Linux key:

| Action | macOS | Linux |
|---|---|---|
| Quit, CloseWindow, OpenSettings | Cmd+Q, Cmd+W, Cmd+, | Ctrl+Q, Ctrl+W, Ctrl+, |
| Text field SelectAll, Copy, Cut, Paste, Undo | Cmd+A, C, X, V, Z | Ctrl+A, C, X, V, Z |
| Text field Redo | Shift+Cmd+Z | Ctrl+Shift+Z |
| Text field word left, right, select word left, right | Option+Left, Right, Shift+Option+Left, Right | Ctrl+Left, Right, Ctrl+Shift+Left, Right |
| Text field DeleteWordBackward | Option+Backspace | Ctrl+Backspace |
| Text field DeleteWordForward | Option+Delete | Ctrl+Delete |
| Launcher ScrollDetail | Ctrl+D, Ctrl+U | Ctrl+D, Ctrl+U |
| Launcher slots Secondary, Copy, Reveal, Delete, OpenSettings | Cmd+Return, Cmd+C, Shift+Cmd+R, Cmd+Backspace, Cmd+, | Ctrl+Return, Ctrl+C, Ctrl+Shift+R, Ctrl+Backspace, Ctrl+, |
| Console Clear | Cmd+K | Ctrl+L |
| Console FocusFilter | Cmd+F | Ctrl+F |

Redo has only Ctrl+Shift+Z on Linux. Minimize, HideApp, HideOthers, the
text field's Cmd+Left, Cmd+Right, Shift+Cmd+Left, Shift+Cmd+Right and
Cmd+Backspace (DeleteToStart), and the readline keys (Ctrl+A, Ctrl+E,
Ctrl+U, Ctrl+K, Ctrl+W) stay macOS only.

The text field binds Ctrl+Backspace on Linux in a row of its own,
`text_field::DELETE_WORD_LINUX_KEYS`. `keymap::text_field_keys()`
narrows that row with `!slot_delete`, as it narrows Cmd+Backspace, so
the launcher's delete slot takes the key while the selected entry fills
it.

`slots::slot_key(slot, os)`, `FooterState::for_entry(.., os)` and the
console's `keys::table(os)` and `keys::hints(.., os)` take the system.
`Modifiers::cmd_or_ctrl(os)` is Cmd on macOS and Ctrl on every other
system.

### The system the keys are bound for

`keymap::bind(os, cx)` sets the `KeySystem(os)` global and binds the
keys of `os`. `keys::key_system(cx)` reads it and falls back to
`host_os()` without it. The launcher's key rule, its footer, the
console's hint strip and the hint bar take the system from it, so a key
shown is a key bound. Tests and screenshot scenes that type or show
macOS keys bind them with `keymap::bind(Mac, cx)` on any host.

### Labels

Each `PhysicalKey` and `Modifier` has a `Labels { mac, linux }` of a
`Label { cap, spoken }`, given in one exhaustive `const fn labels()`
match. `Labels::on(os)` reads the Linux labels on every system other
than macOS. `Combo::caps(os)` and `Combo::spoken(os)` build a
combination's caps and words from them, with the modifiers in the
order Control, Alt (Option), Shift, Super (Command) on every system.
Spoken text comes from the labels and never from the caps.

The macOS labels are the glyphs and words the app used before this
decision. On Linux the modifiers are words and the keys keep their
glyphs:

| Key | Linux cap | Linux spoken |
|---|---|---|
| Control | Ctrl | Control |
| Alt | Alt | Alt |
| Shift | Shift | Shift |
| Super | Super | Super |
| Enter | ↵ | Enter |
| Backspace | ⌫ | Backspace |
| Delete | ⌦ | Delete |

Every other key has the same labels on both systems.

The shortcut recorder, `caps_of_accelerator` and `spoken_of_accelerator`
use the macOS labels on every host.

## Consequences

A row's Linux key goes into its `Keys`; a key made at run time from a
`Combo` takes the system as an argument. The tests build every table
for macOS and for Linux. They type the Linux keys into the launcher and
the console with `keymap::bind(Linux, cx)`, and into the text field
with its Linux bindings.

On Linux, Ctrl+A selects all in a text field. The readline keys and
DeleteToStart have no Linux key.

The shortcut recorder and stored accelerators show and speak macOS
labels on Linux until they take the system too.
