# 13. Rank results by frecency

Date: 2026-03-25

## Status

Accepted

## Context

A few letters in the launcher can match many entries, and the launcher has
to decide which one comes first. A fixed ranking always gives the same
order, which makes it predictable. But it does not adapt to what the user
picks.

## Decision

Results are ranked by how well they match and by their frecency, a score of
how often and how recently the user picked them. The host, the part of
Torchsnap that runs the gadgets, adds the frecency to the match score of
each entry. It does so for the rows of every gadget, so a gadget has nothing
to do for it.

**Each use is stored with its time.** When the user runs an action of an
entry, other than opening its settings, the host writes the gadget, the
entry's key and the time into a SQLite database, the `FrecencyStore`. The
uses of an entry add up to its frecency. How much one counts falls in steps
with its age, as in Firefox: a use of the last hours counts ten times as
much as one from two months ago.

**Old uses are deleted.** The store keeps at most 30 uses of an entry, and
none older than 90 days. It looks for old ones when the app starts and every
30 minutes after that (ADR 138), as the app can run for weeks.

**Entries in a view count when the view asks for it.** A view is what a
gadget shows in place of the result list (ADR 6). The host stores the uses
of its entries under the name of the view, apart from those of the result
list. A gadget can ask for the best entries of the result list or of one of
its views, for example to show the most used emoji before the user types.

## Consequences

- Torchsnap keeps on disk what the user picks. The user can turn this off
  and delete what is stored on the **Frecency** page of the settings.
- The use is stored before the gadget runs the action, so an action that
  fails counts too.
- Keys that start with `view:` are reserved for the entries of views. The
  host stores no use of a row in the result list that has such a key.
