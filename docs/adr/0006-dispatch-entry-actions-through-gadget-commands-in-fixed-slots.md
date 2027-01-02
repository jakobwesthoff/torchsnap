# 6. Dispatch entry actions through gadget commands in fixed slots

Date: 2026-03-25

## Status

Accepted

Amends [8. Route a search to the catalog and to every gadget, and stream the answers](0008-route-a-search-to-the-catalog-and-to-every-gadget-and-stream-the-answers.md)

Amends [22. Manage ZeroTier networks from a query-driven gadget](0022-manage-zerotier-networks-from-a-query-driven-gadget.md)

Amended by [26. Version the gadget API in lockstep, declare it in the manifest and evolve the interfaces additively in two packages](0026-version-the-gadget-api-in-lockstep-declare-it-in-the-manifest-and-evolve-the-interfaces-additively-in-two-packages.md): the answer to an action is a list of effects, such as `dismiss` or `open-settings`.

Amended by [34. Bind every key from key tables with a column per system and draw shown keys from them](0034-bind-every-key-from-key-tables-with-a-column-per-system-and-draw-shown-keys-from-them.md): the slot keys come from one table for both systems, and a key held down runs its slot once.

Amended by [47. Take search prefixes from gadget code and remove the 0.7 gadget interfaces](0047-take-search-prefixes-from-gadget-code-and-remove-the-0-7-gadget-interfaces.md): an action reaches the gadget only as an event of `gadget-events.update`, as the older interfaces are gone.

Amended by [143. End every call the user starts in one place and call its failure fail](0143-end-every-call-the-user-starts-in-one-place-and-call-its-failure-fail.md): the host ends an action's call and records its failure, and a slot without an action or an entry that is gone answers that nothing ran.

Amended by [145. Tell the user what did not work and why in one sentence](0145-tell-the-user-what-did-not-work-and-why-in-one-sentence.md): the footer reads `<title>: <sentence>`, and the sentence says what did not work and why.

## Context

A result entry needs more than one action: a file offers open, copy path and
reveal, a link offers open and copy. A launcher with Enter as its only action
makes the user leave it for every secondary operation. An action id that the
host interprets, and a payload that the gadget derives from the entry id,
tie the host to what each gadget means by an action.

## Decision

**Each action carries a command.** A command is a gadget-defined value that
the host stores with the entry and hands back unchanged when the user runs
the action, and it never inspects it. It reaches the gadget as the event
`gadget-event::action(string)`. The Rust SDK encodes commands as JSON, and a
gadget in another language chooses its own encoding. The entry's id is for
frecency, the entry store and list order, and a gadget does not read it to
learn what the user chose.

**Actions sit in six fixed slots.** An entry's actions are a record with one
optional action per slot (`Actions` in `torchsnap-ui-kit`, `Slot` with the
wire names `primary`, `secondary`, `copy`, `reveal`, `delete` and
`open-settings`). An action has an optional `label`, the `command` and a
`destructive` flag. The slot alone decides the key, and
`slot_key(slot, os)` in `windows/launcher/slots.rs` is the one table
of them (ADR 34):

| Slot | macOS key | Linux key | Label |
|---|---|---|---|
| `primary` | Enter, click on the row | Enter, click on the row | required |
| `secondary` | Cmd+Enter | Ctrl+Enter | required |
| `copy` | Cmd+C | Ctrl+C | default "Copy" |
| `reveal` | Cmd+Shift+R | Ctrl+Shift+R | default "Reveal in Finder" |
| `delete` | Cmd+Backspace | Ctrl+Backspace | default "Delete" |
| `open-settings` | Cmd+, | Ctrl+, | default "Open settings" |

The default labels are the same English text on every platform, and a
`primary` or `secondary` action without a label shows the entry's title.
The order of the record's fields has no meaning, and an empty slot has no
key and no footer hint. The same command may fill several slots. There is no
action palette: each action runs by the key of its slot or by a click on its
hint. Gadget-defined bindings are not part of this decision.

**The open-settings slot opens the settings.** A gadget answers its command
with the effect `open-settings`, which opens the Settings window on the
gadget's section.

**The footer shows the hints on one line.** The footer is `HintBar::HEIGHT`
high in every state. The primary hint stands on the left. `HintBar::new`
decides in the prepaint of a canvas, where the frame's width is known, how
many of the other hints fit beside it, and replaces the rest with a hint
"... N more" whose first key cap is "...". The primary hint is cut when it
alone is wider than the bar. Pointing at "... N more" or clicking it opens
the hidden hints as a popover list. It opens at once, closes when the pointer
leaves the hint and the list, on a click outside and on a click on one of
its rows, keeps Escape's meaning while it is open and is not opened by the
keyboard. A click on a row runs the GPUI action its key is bound to
(`RunSlot` for a slot, `Cancel` for Escape, `ScrollDetail(true)` for the
scroll hint), and a row of a hint without an action only shows it. The hints
that stay on the line are not clickable.

The list stays inside the launcher window and may reach beyond the card and
the view. It opens above or below "... N more", on the side where the window
has more room, and scrolls only when that side has less room than it needs.
It ends at the hint's right edge when the hint stands in the window's right
half. `HintBar` takes no area: the list always uses the window's bounds. The
list covers what lies under it, so a click on it outside the card runs its
row and does not reach the window's handler that dismisses the launcher. The
pointer may leave the card for the list without closing it.

**A failed action shows in the footer.** While a launcher action has failed,
the footer shows one error line in place of its hints. It reads
`<title> failed: <message>`, with the entry's title as lead. The line goes
away when the query changes and when the launcher is dismissed.

## Consequences

Below a short card the window keeps the room the tallest card would take,
so the list of a card of one row opens below the card, over the window's
transparent part. A taller card leaves more room above, and the list opens
upwards over the rows and, where it needs to, the headroom of the mascot.

An entry's default action is the one in the `primary` slot, whatever its
label, and a secondary action is reachable only through a filled slot.
