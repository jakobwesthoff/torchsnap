# 100. Keep the gadget with the app's commands always on

Date: 2026-12-28

## Status

Accepted

Amends [97. Ship the app's commands as a gadget that asks for each one](0097-ship-the-app-s-commands-as-a-gadget-that-asks-for-each-one.md)

Amends [12. Let the host own a gadget's enable state, show a failed start and turn a crashed gadget off](0012-let-the-host-own-a-gadget-s-enable-state-show-a-failed-start-and-turn-a-crashed-gadget-off.md)

Amended by [115. Start a crashed gadget again and turn it off at its fourth crash within an hour](0115-start-a-crashed-gadget-again-and-turn-it-off-at-its-fourth-crash-within-an-hour.md): a crashed gadget starts again by itself, and only the fourth crash within an hour turns it off.

Amended by [129. Keep the user's switch when a gadget crashes](0129-keep-the-user-s-switch-when-a-gadget-crashes.md): a crash no longer sets `enabled.<id>` to false, and the button on the card is **Retry**, which starts the gadget without writing the key.

## Context

The Torchsnap Commands gadget puts Quit Torchsnap, Settings, Check for
Updates and Developer Tools into the launcher. ADR 97 gives it a switch like
every bundled gadget, so the user can turn these entries off.

## Decision

The user can't turn the Torchsnap Commands gadget off.
`gadgets/bundled.toml` lists such gadgets under `always_on`, and every id
there also stands under `gadgets`, which reserves it. The loader hands the
list to the host, as it does with the bundled ids. The app's adapter marks the
gadgets in the description Settings reads, so Settings know neither the file
nor the ids. The gadget API, the manifest and the gadget stay as they are.

`enabled.<id>` stays the only state. At start the host sets it to true for
these gadgets, also when false is stored.

A crash works as ADR 12 has it: the gadget stops and `enabled.<id>` goes to
false, and nothing restarts it automatically. The card that reports the crash
has a **Restart** button, which sets the key to true, and reads
"<name> crashed. Details in the log file."

The list of gadgets shows the badge **Always on** instead of a switch and the
**Bundled** badge. The gadget keeps its page and its sidebar entry, where the
row **Enabled** has the badge in place of the switch and says "Part of
Torchsnap, so you can't turn it off."

The list is the only mechanism. There is no manifest key, no signature and no
class of system gadgets.

## Consequences

- The user can no longer turn the four entries off.
- The host writes `enabled.<id>` besides a crash: at every start of an
  always-on gadget.
- A settings file edited by hand can turn such a gadget off until the next
  start.
