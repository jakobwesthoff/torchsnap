# 176. Ship the app's commands as a gadget that is always on

Date: 2026-12-27

## Status

Accepted

## Context

The launcher has a few entries that concern Torchsnap itself: Quit
Torchsnap, Settings, Check for Updates and Developer Tools. Entries in the
launcher come from gadgets, and every gadget we ship is a WASM component,
which can call only what the host offers it (ADR 197). So these entries need
a gadget too, and the host has to offer it the commands.

Like other gadgets, it could be turned off in Settings. The user would then
lose all of these entries.

## Decision

**The entries come from a bundled gadget, Torchsnap Commands, which the user
can't turn off.**

**It runs the commands through an interface that every gadget may use**,
`app-commands`. The interface has one function for each command, such as
`quit`. Two rules limit it:

- The manifest, the file in which a gadget says what it needs, has to name
  each command. The install review shows one line for each of them.
- A call only works within 30 seconds of something the user did with the
  gadget, the same as for opening a link (ADR 169).

**`gadgets/bundled.toml` lists the gadgets that are always on.** The host
switches them on at every start, also when the stored setting says off.
Settings shows the badge **Always on** in place of the switch. There is no
key in the manifest and no class of system gadgets for this. Such a gadget
also gets no special treatment when it crashes (ADR 186).

**Developer Tools depends on the developer console.** While the console is
off, the launcher leaves the entry out, and the app ignores the command when
a gadget calls it.

## Consequences

- A gadget of somebody else can ask to quit Torchsnap or to open its
  Settings. The user sees this in the install review.
- Quitting turns off every gadget, also the one whose call asked for it. So
  that call can end with the error that the gadget was turned off. By then
  the windows are closed.
- The id of the gadget and those of its entries stay as they are, as the
  host stores under them how often an entry was used.
