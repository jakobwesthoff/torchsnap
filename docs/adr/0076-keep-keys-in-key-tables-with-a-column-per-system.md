# 76. Keep keys in key tables with a column per system

Date: 2026-12-10

## Status

Accepted

Amends [34. Bind every key from one table and draw shown keys from it](0034-bind-every-key-from-one-table-and-draw-shown-keys-from-it.md)

Amended by [80. Bind the Linux keys and name keys in the labels of the system they are bound for](0080-bind-the-linux-keys-and-name-keys-in-the-labels-of-the-system-they-are-bound-for.md)

## Context

Under ADR 34 every window module exported a `bindings()` function that
built `KeyBinding`s from macOS keystrokes, the `app` keys were keystroke
constants in `keymap.rs`, and `keymap::text_field_bindings()` found the
text field's Cmd+Backspace and Ctrl+U by their keystroke to change their
context. A keystroke was written for one system only.

The app is to get keys for Linux. Adding the key of another system to a
binding has to be a change in one place.

## Decision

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

`keymap::all_bindings(os, cx)` builds the bindings of `os` in the order
of ADR 34. `keymap::install(os, cx)` installs them with the `app` action
handlers, and `keymap::init` installs the host's (`keys::host_os`). The
launcher's and the console's `bindings(os, cx)` add the bindings they
make at run time from `Combo`s: the launcher's `NoAction` for Cmd+, and
the console's keys. Those stay outside the key tables and bind the same
keystroke on every system.

`keymap::text_field_keys()` narrows the text field's Cmd+Backspace with
`!slot_delete` and its Ctrl+U with `!detail_overflow`, the contexts of
ADR 34. It finds the two rows by `text_field::DELETE_TO_START_KEYS` and
`text_field::LINE_DISCARD_KEYS`, the `Keys` the text field's table binds
them with.

The tray's Quit item reads its accelerator from
`app_keys().key_of::<Quit>(host_os())` and has none when the host has no
Quit key. This replaces the keystroke constants of ADR 34.

The macOS keys are those of ADR 34. Rows with Cmd keys, the Option word
keys, the text field's Ctrl readline keys and the launcher's Ctrl+D and
Ctrl+U are written with `mac()`; every other row with `all()`. No row has
a Linux key of its own.

The tests build every table for macOS and for Linux on any host. They
check that no keystroke is bound twice in one context on one system and
that Quit and OpenSettings have a macOS key. Tests that type keys
install the macOS keys.

## Consequences

On Linux the app binds only the rows written with `all()`. The Cmd keys,
the Option word keys and the Ctrl keys written with `mac()` are unbound
there until their rows get a Linux key.

The Linux key of a row goes into its `Keys`, in the table that binds
it. For the text field's two narrowed rows that is the constant they
are bound with, which the narrowing reads too.
