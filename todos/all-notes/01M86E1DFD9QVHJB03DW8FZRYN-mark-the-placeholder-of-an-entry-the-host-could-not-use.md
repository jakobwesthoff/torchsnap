---
title: "Mark the placeholder of an entry the host could not use"
kind: improvement
component: ui
origin: discussion
tags: [ux, accessibility, gpui-rewrite]
---
# Mark the placeholder of an entry the host could not use

When a gadget sends a list item the host cannot use, the validator keeps
its place as an inert slot (`gadgets/gadget-ui/src/valid_view.rs`,
`ValidSlot::Inert`), and the app draws an empty row of row height that the
user can select but not act on. Causes: no usable key, a key an earlier
item or the inline already took, a blank title, a newer UI level without
a fallback, an action over the payload cap. The gadget gets a warn record
in the console. The app test
`crates/torchsnap-app/src/shared/gadget_view/hostile_tests.rs`
(`two_items_with_one_key_are_drawn_as_one_item_and_one_placeholder`) pins the empty row's height.

## Decisions

- Jakob, 2026-11-24 (asqr 01M86CG4Z4447CMWKP8KNN4FV4): keep the
  placeholder, so the positions of the following items stay stable (they
  matter for paging large lists).
- Jakob's note on the same answer: "sollten wir das vielleicht im eintrag
  kenntlich machen anstelle eines leeren eintrags?"
- Jakob, 2026-11-24 (asqr 01M86MQGK6E9XM5WK6AV4A6D0M), after the lead
  explained that dropping the entry would shift the positions of windowed
  lists (sections, selection, the next window): a visible error row, not
  an empty row, not skipped invisibly, not dropped.

## What to build

Draw the inert slot as one muted line, for example "Entry unavailable",
with the same accessibility label, so a screen reader does not announce
an empty row. The whole view belongs to one gadget, so the row names no
gadget. The cause stays in the console for the author. Show the final
wording and a capture of the row to Jakob before the merge.
