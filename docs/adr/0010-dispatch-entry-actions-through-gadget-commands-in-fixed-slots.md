# 10. Dispatch entry actions through gadget commands in fixed slots

Date: 2026-03-25

## Status

Accepted

## Context

An entry in the launcher often needs more than one action. A file can be
opened, its path can be copied and it can be shown in the file manager. If
Return ran the only action, the user would have to leave the launcher for
everything else.

Two sides take part in an action. The host, the part of Torchsnap that draws
the launcher, notices the key press. The gadget that sent the entry knows
what should happen. So the host needs a way to tell the gadget which action
the user chose, and the user needs keys that mean the same everywhere. An
action id that the host interprets would tie the host to what each gadget
means by an action. So would a gadget that derives what to do from the id of
the entry.

## Decision

**Each action carries a command, which only the gadget understands.** A
command is a text that the gadget sends along with the entry. The host keeps
it, never looks into it and hands it back unchanged when the user runs the
action. The gadget receives it as an event. With the Rust SDK a command is a
value of the gadget's own type, written as JSON. A gadget in another
language can write it in any other way.

The id of an entry has other jobs. The host uses it to find the entry, to
order the list and to remember what the user picks (ADR 13). A gadget does
not read it to learn what the user chose.

**Actions sit in six fixed slots**: primary, secondary, copy, reveal, delete
and open settings. An entry fills the slots it has an action for. The slot
alone decides the key. Return always runs the primary action, as does a
click on the entry, and on macOS Cmd+C runs the copy action, whichever
gadget the entry comes from. Only while text in the search field is selected
does Cmd+C copy that text instead. `slot_key` in the launcher's `slots.rs`
is the one table of these keys (ADR 81).

- The same command may fill several slots, so that two keys do the same.
- The copy, reveal, delete and open settings slots have a label of their
  own, such as "Copy". The gadget can replace it. For primary and secondary
  the gadget gives the label, as their meaning differs from entry to entry.
- An empty slot has no key and no hint in the footer.
- The open settings slot is for the settings of the gadget. The gadget
  answers its command with the effect `open-settings`, and the host opens
  the Settings window at that gadget.

There is no palette that lists all actions of an entry for the user to
search. Each action runs by the key of its slot or by a click. Keys that a
gadget defines itself are not part of this decision.

## Consequences

- An entry has at most six actions, and an action that fits no slot has no
  place.
- A gadget decides what stands in the primary slot, and Return runs it,
  whatever its label says.
- The default labels are the same English texts on every system. The reveal
  slot says "Reveal in Finder" on Linux too, unless the gadget gives a
  label.
- A primary or secondary action without a label shows the title of the
  entry.
