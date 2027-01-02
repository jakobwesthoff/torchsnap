# 154. Read a launch's arguments as one of four outcomes

Date: 2026-12-10

## Status

Accepted

## Context

Somebody can start Torchsnap while it is already running. The second start
hands its arguments to the running app and ends (ADR 152). What the user
wants from such a start depends on how it came about.

On Linux, a start is also how the user opens the launcher with a key.
Torchsnap registers no global shortcut there. Instead, the user sets up a
shortcut in the desktop's settings that runs `torchsnap`. A gadget can have
a shortcut too, such as the one that opens the clipboard history. So there
has to be a command for each of these as well.

## Decision

The arguments of a launch mean exactly one of four things. They are checked
in this order, and the first that fits counts:

1. **Paths** are gadget archives to install. Each goes into the install
   queue (ADR 36).
2. **`--trigger <gadget id>/<shortcut id>`** does what a press of that
   gadget's shortcut does. It works for the shortcuts of every gadget.
3. **`--show-launcher`** shows the launcher.
4. **Anything else**, also no argument at all, does what the global shortcut
   does: it shows the launcher, or hides it when it is open. On the last
   page of the welcome window it finishes the welcome.

The function `route` in `crates/torchsnap-app/src/app/single_instance.rs`
makes this choice.

**A first start is quieter.** When no Torchsnap was running, the start goes
by the same four, with two differences. Without an argument it shows
nothing, as the start at login and the restart after an update run the app
that way. And when the welcome window opens, `--trigger` and
`--show-launcher` do nothing, so that nothing covers it.

## Consequences

- On Linux the settings page of a gadget shows the command for its shortcut,
  at the place where the user records a shortcut on macOS.
- A `--trigger` that names no shortcut of an active gadget only writes a
  warning to the developer console. The command itself reports no error, as
  it has ended by then.
- Flags that Torchsnap does not know are ignored. So a mistyped
  `--show-launcher` toggles the launcher.
