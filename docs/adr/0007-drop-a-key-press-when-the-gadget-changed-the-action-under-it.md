# 7. Drop a key press when the gadget changed the action under it

Date: 2026-03-25

## Status

Accepted

Amended by [217. Let programs press keys and run entries over the control channel](0217-let-programs-press-keys-and-run-entries-over-the-control-channel.md): a `run` over the control channel is not held back.

## Context

The user looks at the selected entry of the launcher and presses Return to
run its action. What the entry shows can change shortly before the key
arrives. A view of a gadget (ADR 6), for example, has a timer that loads its
list again, and now another entry stands where the user was looking. Rows of
the result list can change in the same way, when the host runs a search
again because a gadget has something new (ADR 180).

The key press was meant for the old entry. If it ran the new one, the
launcher would do something the user never saw.

## Decision

**For 400 ms after such a change, the launcher does not run the selected
entry.** It drops the key press and says "Changed, press again" in the
footer. A press that was meant for the old entry arrives within this time. A
later one counts for what is there now.

The launcher only does this when the gadget made the change on its own. When
the user types and the list changes, this is the answer they wait for, and
Return runs at once.

**In a view**, a change is the gadget's own when something other than the
user's input caused it, such as a timer, a changed setting, a message of the
gadget to its view or a query that the gadget set itself. One such event is
enough, also when the same call answers a key press of the user. Opening a
view never counts, nor does opening it again on the way back from another
view.

Such a change holds the action back in two cases:

- The selected entry now shows or runs something else. The 400 ms count from
  that change, even if later updates leave the entry as it is.
- The change moved the selection to another entry.

**In the result list**, only a refresh, which is the repeated search from
above, holds the action back. It does so when it changed the selected row. It
also does so when it changed the selected inline view, the view of a gadget
above the rows (ADR 84), let that view take the selection from a row, or took
it away while it was selected.

**Once the user types, moves the selection or points at another entry**, the
launcher holds nothing back any more, in a view and in the result list. The
user then chose from what is on screen.

## Consequences

An inline view that belongs to the first answer of a slow gadget is not a
refresh. It can arrive late and take the selection from a row, and Return
then runs its action at once.
