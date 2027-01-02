# 84. Show one inline view of a gadget above the results

Date: 2026-11-27

## Status

Accepted

## Context

When the user types in the launcher, Torchsnap asks the gadgets for results
and shows them as one list. Every result is a row with an icon, a title and
a subtitle, whichever gadget it comes from.

Some answers are no list. When the user types `2+2`, the calculator has one
result, and it wants to show the value and the expression in a layout of its
own. Several gadgets can have such an answer to the same query. So it has to
be clear which one is shown and how it stands beside the rows.

## Decision

**A gadget can answer a search with one inline view beside its rows, and the
launcher shows one of these views above the result list.** An inline view is
a small tree of layout primitives (ADR 83) with a title, a score and
actions. Its content is for display only, and its actions belong to the view
as a whole.

**A gadget needs the permission `inline-view` for it.** The view stands
above all results without the user having asked for this gadget. So the
gadget declares the permission in its manifest, and the user sees it in the
review before the installation.

**The highest score wins.** A gadget gives its view a score from 0 to 1,000.
When two are equal, a gadget that ships with Torchsnap goes first, and then
the lower gadget id. During development, a gadget from the repository counts
as shipped when `gadgets/bundled.toml` lists it.

**The view is the first entry of the results.** It is selected as soon as it
appears, unless the user has already moved the selection. Down leads to the
first row, and Up from there back to the view. While it is selected, the
action keys run its actions. The focus stays in the search field all the
time, so the user can go on typing.

**An action runs only for the view that is on screen.** The winner can
change while the user reaches for a key. The host, the part of Torchsnap
that runs the gadgets, gives each winner a new number, and the launcher
names that number when it runs an action. If the host shows another view by
then, nothing runs.

**The view stays small.** Its frame is as high as its content needs, from 56
to 140 points. What doesn't fit is cut off at the bottom. The result list
gets the rest of the height, so the launcher never grows beyond its window.

**A view that breaks a rule is not shown.** The host checks it like every
tree of a gadget (ADR 181). The rows of the same answer are not affected.
The launcher's footer names the gadget and the broken rule for a few
seconds. This happens at most once every two seconds per gadget, because a
gadget can get it wrong on every key press.

## Consequences

- When the host asks a gadget again for the same query (ADR 180), the gadget
  has to send its inline view again. An answer without one takes the view
  away.
- A gadget without the permission gets no error. The host drops the view and
  writes that to the gadget's console.
- The user can't choose which gadget goes first. Only the score decides, and
  each gadget sets its own.
