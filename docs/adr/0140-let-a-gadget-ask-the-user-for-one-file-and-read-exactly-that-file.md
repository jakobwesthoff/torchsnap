# 140. Let a gadget ask the user for one file and read exactly that file

Date: 2026-12-07

## Status

Accepted

## Context

Some gadgets work on a file of the user. The dictionary, for example,
imports its words from a word list that the user has on their disk. The code
of a gadget can't open files by itself. It reads them through the host, the
part of Torchsnap that runs the gadgets.

Normally the host lets a gadget read only the paths that its manifest names.
That does not fit here. The author of the gadget can't know where the user
keeps the file, so there is no path to write into the manifest.

## Decision

The gadget asks for a file, and the host opens the system's file panel for
it. What the user picks there is the grant. The gadget can read exactly this
file and nothing else.

```toml
[permissions.filesystem]
pick = true
```

With this permission, a gadget calls `filesystem::pick_file` from anywhere
in its code, also from a view or from work in the background. It gets the
name of the file and a reader, which reads the file in parts (ADR 142), or
the answer that the user cancelled.

**No copy.** The host could copy the file into the gadget's folder instead.
That copy would take as much room as the file itself.

**Not a control of the settings page.** An item in the manifest that shows
the panel would tie it to one row of one page. A gadget that wants a button
there declares an item that runs an action (ADR 183), and calls `pick_file`
when the action arrives.

**The gadget goes on while the panel is open.** The pick is a request that
runs in the background (ADR 108), and the gadget's other calls run
meanwhile.

**The host checks the file's extension after the choice.** A gadget can say
which extensions it takes, but the file panel of GPUI, the UI framework,
can't filter by them. So the panel shows all files. When the choice doesn't
fit, the gadget gets a sentence that it can show to the user.

**One panel for each gadget at a time.** The host can't close a panel that
is open. When the gadget no longer waits for the answer, the panel stays on
screen until the user answers it, and the host throws the answer away. Until
then, the host refuses another pick.

## Consequences

- The grant ends when the gadget stops, for example when Torchsnap quits.
  The gadget then has to ask again. An import that was cut off this way
  can't go on by itself.
- The gadget reads the file as it is on the disk. When another program
  writes to it meanwhile, the gadget sees the change. A file that is renamed
  over it changes nothing, as the reader keeps the file it has opened.
