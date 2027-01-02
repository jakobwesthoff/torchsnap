# 120. Publish a gadget's catalog instead of asking for it

Date: 2026-11-21

## Status

Accepted

## Context

A gadget's catalog is a list of entries that it knows beforehand, such as
the installed apps. The host, the part of Torchsnap that runs the gadgets,
matches this list against what the user types (ADR 15).

The host could ask each gadget for its catalog on every key press. But a
gadget works on only one call at a time (ADR 107). When it is busy, the host
would have to wait or to use an old list, and the catalogs are the part of a
search that should show at once.

## Decision

A gadget sends its catalog to the host when it has changed, and the host
keeps it. A search reads what the host has and calls no gadget for it, so a
busy gadget does not hold it up.

The gadget calls `catalog.publish` with the whole list, which replaces the
one before. An empty list clears it. It may do so in any call and needs no
permission for it.

**A list that breaks a rule changes nothing.** The host checks the entries
like the rows of a search answer, with limits of their own (ADR 181). When
it refuses a list, the previous one stays, so a single bad list does not
make all entries of the gadget vanish. The call goes on and returns the
reason, and the log gets a warning.

**In Rust, a gadget only says what its catalog is.** The function
`Gadget::catalog` returns the whole list. The SDK asks for it at the end of
each call that may have changed the gadget's data, and publishes it when it
differs from the one before.

**Icons are looked up when the host reads the list.** To find the icon of an
app can take a while, and the time of the gadget's call is limited. So the
host does it on the first search after a publish. An icon that was not there
yet is looked up again at the next search, and only this one.

**The list goes with the gadget.** When a gadget is turned off or crashes,
its entries are gone, and a new start publishes them again.

## Consequences

- The SDK does not notice when a list changes for another reason than such a
  call, for example because it depends on the time. The gadget has to keep
  what the list depends on in its own data and change it in `update`.
- The score of an entry and the marks of matching letters have no effect in
  a catalog. The host sets both for each query.
- A new list shows in the search that is on the screen and not only after
  the next key press (ADR 180).
