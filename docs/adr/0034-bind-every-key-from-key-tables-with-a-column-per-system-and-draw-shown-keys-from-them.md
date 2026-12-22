# 34. Bind every key from key tables with a column per system and draw shown keys from them

Date: 2026-11-17

## Status

Accepted

Amends [5. Run launcher views as gadget sessions](0005-run-launcher-views-as-gadget-sessions.md)

Amends [6. Dispatch entry actions through gadget commands in fixed slots](0006-dispatch-entry-actions-through-gadget-commands-in-fixed-slots.md)

Amends [7. Use keyboard-first interaction model with frecency ranking](0007-use-keyboard-first-interaction-model-with-frecency-ranking.md)

## Context

Keys appear in two places: the key map that binds them and the UI that
shows them (the tray menu, the launcher footer, tooltips). When both
spell a key separately, they drift apart.

A binding in a text field's context is deeper than the launcher's, so a
plain Cmd+Backspace of the text field won over the launcher's delete slot
key whenever the selected entry had a delete slot.

A key that stays down repeats on the platform, and GPUI marks each repeat
with `KeyDownEvent::is_held`. Only the host's confirmation dropped
repeats. A held Return whose press opened a gadget's kit dialog repeated
into the dialog and confirmed it, and with "Confirm destructive actions"
off a held Cmd+Backspace ran the delete slot on every repeat.

GPUI (`Window::dispatch_key_event`) runs the bindings of a keystroke
first and the key listeners only when no binding's handler took the key.
The handler of a binding gets the action, not the event, so it cannot
tell a repeat from a press. In a launcher view Return runs the selected
actionable through the Primary slot's binding, a kit dialog's confirm
button included, since the focus stays outside the dialog's buttons or
on their group.

A keystroke written for one system binds only there. The app runs on
macOS and Linux, and adding the key of another system to a binding has
to be a change in one place. Key caps and spoken key names differ
between the systems.

## Decision

### Key tables

`torchsnap_ui::key_table` holds the keys. `Keys` is one keystroke per
system, a macOS one and a Linux one. `all("enter")` is the same
keystroke on both; `mac("cmd-c")` and `linux("ctrl-c")` set one system
and chain with `.linux()` and `.mac()`. Setting a system's key twice,
also after `all()`, panics. `Keys::on(os)` is the keystroke on `os`;
every system other than macOS takes the Linux key.

A `KeyTable` is a list of rows of keys, action and key context:

- `bindings(os)` builds a `KeyBinding::new` for each row that has a key
  on `os`, in row order, and leaves the others out.
- `key_of::<A>(os)` is the key of the first row of action `A` on `os`.
- `narrow::<A>(keys, condition)` appends `&& condition` to the context of
  the row that binds `keys` to `A` and panics when no row does.
- `append` puts another table's rows after its own.

Each module with keys written in code has a `keys()` function that
returns its table, with the rows aligned in the columns keys, action and
context: the text field, the modal, `actions::focus_keys(context)`,
`keymap::app_keys()`, the launcher, the settings window and its view
item, the welcome window and the update window.

`keymap::all_bindings(os, cx)` lists every binding of the app on `os`
except the launcher's slot keys (below): the `app` keys, the text
field's keys, then the launcher, console, settings, welcome and update
keys, and the modal's. No window init binds keys. `keymap::bind(os, cx)`
sets the `KeySystem(os)` global and binds the keys of `os`;
`keymap::install(os, cx)` installs them with the `app` action handlers,
and `keymap::init` installs the host's (`keys::host_os`) in the keymap
step. The launcher's and the console's `bindings(os, cx)` add the
bindings they make at run time from `Combo`s, for the system they are
given: the launcher's `NoAction` for the open-settings slot key and the
console's keys (`keys::table(os)`).

`keys::key_system(cx)` reads the `KeySystem` global and falls back to
`host_os()` without it. The launcher's key rule, its footer, the
console's hint strip and the hint bar take the system from it, so a key
shown is a key bound. Tests and screenshot scenes that type or show
macOS keys bind them with `keymap::bind(Mac, cx)` on any host.

### The keys

| Action | macOS | Linux |
|---|---|---|
| Quit, CloseWindow, OpenSettings | Cmd+Q, Cmd+W, Cmd+, | Ctrl+Q, Ctrl+W, Ctrl+, |
| Minimize | Cmd+M | none |
| HideApp, HideOthers (every window) | Cmd+H, Opt+Cmd+H | none |
| Text field SelectAll, Copy, Cut, Paste, Undo | Cmd+A, C, X, V, Z | Ctrl+A, C, X, V, Z |
| Text field Redo | Shift+Cmd+Z | Ctrl+Shift+Z |
| Text field word left, right, select word left, right | Option+Left, Right, Shift+Option+Left, Right | Ctrl+Left, Right, Ctrl+Shift+Left, Right |
| Text field DeleteWordBackward | Option+Backspace | Ctrl+Backspace |
| Text field DeleteWordForward | Option+Delete | Ctrl+Delete |
| Text field Cmd+Left, Cmd+Right, Shift+Cmd+Left, Shift+Cmd+Right, DeleteToStart (Cmd+Backspace) | as named | none |
| Text field readline keys | Ctrl+A, Ctrl+E, Ctrl+U, Ctrl+K, Ctrl+W | none |
| Launcher ScrollDetail | Ctrl+D, Ctrl+U | Ctrl+D, Ctrl+U |
| Launcher slots Secondary, Copy, Reveal, Delete, OpenSettings | Cmd+Return, Cmd+C, Shift+Cmd+R, Cmd+Backspace, Cmd+, | Ctrl+Return, Ctrl+C, Ctrl+Shift+R, Ctrl+Backspace, Ctrl+, |
| Console Clear | Cmd+K | Ctrl+L |
| Console FocusFilter | Cmd+F | Ctrl+F |

`Modifiers::cmd_or_ctrl(os)` is Cmd on macOS and Ctrl on every other
system. The tray's Quit item reads its accelerator from
`app_keys().key_of::<Quit>(host_os())` and has none when the host has no
Quit key.

The `app` actions (Quit, CloseWindow, Minimize, OpenSettings,
OpenConsole, CheckForUpdates, HideApp, HideOthers) are global actions
registered by `actions::init`. CloseWindow dismisses the launcher
through its control and otherwise closes the active window through
`registry::close`.

### The text field and the launcher

The text field's keys are one table, shared by every window with a text
field: the launcher's search input, the console's filter and the
settings pages' fields. The readline keys are in it; the launcher's
table holds the launcher's own keys only.

`keymap::text_field_keys()` narrows three rows of the text field.
Cmd+Backspace (`text_field::DELETE_TO_START_KEYS`) and, on Linux,
Ctrl+Backspace (`text_field::DELETE_WORD_LINUX_KEYS`, a row of its own)
get `!slot_delete`. `slot_delete` is the key the launcher's context
carries while the selected entry has a delete slot, so the field takes
the key in every window and in the launcher without a delete slot, and
the slot key runs in the launcher with one. Ctrl+U
(`text_field::LINE_DISCARD_KEYS`) gets `!detail_overflow` for the same
reason: while a launcher view's detail overflows, Ctrl+U scrolls it.

The launcher's slot keys come from `slots::slot_key(slot, os)`, the one
table of them, which draws the footer's key caps (ADR 6,
`FooterState::for_entry(.., os)`) and feeds the rule below. The result
list follows the pointer only when it moved to another row, and a key
press that moved the selection stays in force until then (`HoverGate`,
ADR 7).

The slot keys are not in `keymap::all_bindings()`. One
`capture_key_down` listener on the launcher window's root,
`Launcher::key_rule`, matches them and drops repeats. It drops a repeat
of Return or Space, with any modifiers, while an overlay (the host's
confirmation or a view's) shows. It matches the slot keys itself:
`actions::slot_keys` builds them from `slots::slot_key` and the key
context each slot needs, and the rule matches a key down against them
with GPUI's `KeyBinding::match_keystrokes` and the predicate's
`depth_of` on `Window::context_stack`, as the keymap would. A match
stops the key: a press runs the slot once, a repeat runs nothing. Any
other key goes on, so a held letter still repeats into the search field.
The confirmation's own key listener answers a press and leaves repeats to
the rule. GPUI's keystroke observers skip a key a listener stopped, so
the rule clears the footer line itself before it runs a slot.

A binding in a deeper context with the same keystroke still runs before
the rule, so the text field's delete keys carry the condition above,
and its Return (`Submit`) passes the key on. A test that runs a slot by
key needs no key up, as with a binding: `simulate_keystrokes` sends a
press with `is_held` false.

### Labels

Each `PhysicalKey` and `Modifier` has a `Labels { mac, linux }` of a
`Label { cap, spoken }`, given in one exhaustive `const fn labels()`
match. `Labels::on(os)` reads the Linux labels on every system other
than macOS. `Combo::caps(os)` and `Combo::spoken(os)` build a
combination's caps and words from them, with the modifiers in the
order Control, Alt (Option), Shift, Super (Command) on every system.
Spoken text comes from the labels and never from the caps.

The macOS labels are the macOS glyphs and words. On Linux the modifiers
are words and the keys keep their glyphs:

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

### Tests

The tests build every table for macOS and for Linux on any host. They
check that every binding parses, that no keystroke is bound twice in one
context on one system, that no text-field keystroke is an `app`
keystroke, that every binding without a context has a handler, and that
Quit and OpenSettings have a macOS key. Each window module's own tests
check that its bindings have a handler on the path from the focused
element; the text field's keys are checked in the launcher, the console
filter and a settings field. They type the Linux keys into the launcher
and the console with `keymap::bind(Linux, cx)`, and into the text field
with its Linux bindings.

## Consequences

A row's key for a system goes into its `Keys`, in the table that binds
it. For the text field's narrowed rows that is the constant they are
bound with, which the narrowing reads too. A key made at run time from a
`Combo` takes the system as an argument. User-editable keymaps are not
part of this decision.

Cmd+Backspace in the launcher on macOS, Ctrl+Backspace on Linux, runs
the delete slot of the selected entry, and edits the query when the
entry has none.

On Linux, Ctrl+A selects all in a text field. The readline keys and
DeleteToStart have no Linux key.

The shortcut recorder and stored accelerators show and speak macOS
labels on Linux until they take the system too.
