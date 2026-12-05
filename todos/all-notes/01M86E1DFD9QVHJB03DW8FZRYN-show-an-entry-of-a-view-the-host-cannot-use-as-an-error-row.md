---
title: "Show an entry of a view the host cannot use as an error row"
kind: improvement
component: ui
status: needs-discussion
origin: discussion
tags: [ux, accessibility, gpui-rewrite]
---
# Show an entry of a view the host cannot use as an error row

When one row of a view's list or grid breaks a rule of the host's check,
the host refuses the whole tree. The decisions below ask for the row to
stay in its place as a visible error row instead; under the current
check that needs a rule of the specification changed, so it is open.

## What happens now

- The check of a tree of primitives
  (`gadgets/gadget-ui-host/src/primitive_check.rs`) repairs nothing: a
  key that is not usable (`MissingKey`), a key an earlier sibling took
  (`DuplicateKey`), a blank title (`BlankTitle`), an action over the
  payload cap (`ActionTooLarge`) and every other broken rule refuse the
  tree with the node's path and the reason. `docs/spec/gadget-ui.md`,
  "Wire format", states it: "The host repairs nothing".
- The launcher (`crates/torchsnap-app/src/windows/launcher/view.rs`,
  `ViewTrouble`) keeps the last good tree and shows the reason in the
  footer; a refused tree for a query the last good tree did not answer
  shows nothing, and a refused first tree leaves the view empty under
  the footer's reason.
- The renderer (`crates/torchsnap-ui/src/primitive/`) draws only checked
  trees. The only stand-in for a row is the list's `placeholder` tree,
  drawn for a row the gadget has not sent yet.

## Decisions

Made for API 0.11, whose validator kept an unusable row's place as an
empty, selectable but inert row:

- Jakob, 2026-11-24 (asqr 01M86CG4Z4447CMWKP8KNN4FV4): keep the
  placeholder, so the positions of the following items stay stable (they
  matter for paging large lists).
- Jakob's note on the same answer: "sollten wir das vielleicht im eintrag
  kenntlich machen anstelle eines leeren eintrags?"
- Jakob, 2026-11-24 (asqr 01M86MQGK6E9XM5WK6AV4A6D0M), after the lead
  explained that dropping the entry would shift the positions of windowed
  lists (sections, selection, the next window): a visible error row, not
  an empty row, not skipped invisibly, not dropped.

## What the decisions ask for

The row the host cannot use is one muted line, for example "Entry
unavailable", with the same accessibility label, so a screen reader does
not announce an empty row. The whole view belongs to one gadget, so the
row names no gadget. The cause stays in the console for the author. Show
the final wording and a capture of the row to Jakob before the merge.

## Open question

Whether a row-level fault keeps refusing the whole tree, as the check
does now, or the check marks the row and the renderer draws the error
row in its place, which changes the specification's "The host repairs
nothing" for rows of a list or grid.
