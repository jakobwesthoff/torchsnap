# 80. Bind every key from key tables with a column per system

Date: 2026-11-17

## Status

Accepted

## Context

Torchsnap runs on macOS and Linux, and the two use different keys for the
same thing. Copy is Cmd+C on a Mac and Ctrl+C on Linux. The UI framework
GPUI binds a key only as it is written, so a binding for `cmd-c` does
nothing useful on Linux. Giving an action the key of another system should
be a change in one place.

A key also appears in two places. A binding makes it work, and the UI shows
it, for example in the tray menu or the footer of the launcher. When both
spell it on their own, they drift apart.

## Decision

Every key that the code binds stands in a key table. A row of it holds the
key for macOS, the key for Linux, the action and the place in which the key
is active:

```rust
.bind(mac("cmd-q").linux("ctrl-q"), Quit, None)
```

A row can leave out a system, and then the action has no key there. Keys
that are the same everywhere are written with `all("enter")`. Every system
other than macOS takes the Linux key.

**Each part of the app has its own table.** The function `keys()` of a
module returns it, for example for the text field, the launcher and the
settings window. The console builds its table in code for the system it is
given, as the strip with its key hints draws the same entries.
`keymap::all_bindings` puts them together and is the only place that hands
them to GPUI. The launcher's keys for the actions of an entry are not among
them, as they need a rule of their own (ADR 81).

**The UI reads a key from where it is bound.** The tray menu, for example,
asks the table for the key of Quit. `keymap::bind` also notes the system it
binds the keys for, and the hints in the windows show the keys of this
system. So a hint shows a key that works, also in a test that binds the
macOS keys on Linux.

**All text fields share one table.** The search field of the launcher and
the filter of the console take the same editing keys. In the launcher, two
of them can mean something else: Cmd+Backspace, or Ctrl+Backspace on Linux,
deletes the selected entry, and Ctrl+U scrolls a long detail. GPUI prefers
the binding of the inner element, which is the text field. So
`text_field_keys` adds a condition to these rows, and the field gets the key
only while the launcher has no use for it.

## Consequences

- Whoever adds a key adds a row to the table of its module. The tests build
  the tables of both systems on any machine, and they fail when a key is
  bound twice in the same place.
- Cmd+Backspace edits the query when the selected entry has no action for
  deleting, and runs that action when it has one.
- On a Mac, text fields also take the keys known from a shell, such as
  Ctrl+A for the start of the line. They have no Linux key, as Ctrl+A
  selects everything there.
- Keys that the user can change are not part of this decision.
