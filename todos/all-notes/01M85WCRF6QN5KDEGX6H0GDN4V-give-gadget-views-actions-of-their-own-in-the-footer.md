---
title: "Give gadget views actions of their own in the footer"
kind: feature
component: gadget-host
origin: review
tags: [api-design, ux, gpui-rewrite]
---
# Give gadget views actions of their own in the footer

An action can only sit on a row, the inline view or the empty state (API
review FA8, J11). "New note", "Refresh", "Go to parent folder" or "Show
hidden files" have no place once a view's list has rows; the workarounds
(an inline above the list, the action on every row, a fake first row) each
change what the user sees. This item gives views fallback action slots of
their own. It must land before the gadget API is declared 1.0.

## Decisions

- J11 (a), Jakob, 2026-11-21 (after asking for more context): views get
  actions of their own, shown in the footer. When the selected row does not
  fill a slot, the view's action for that slot shows in the footer and runs
  on its key.
- Lead, U7 plan T7 (2026-11-23): its own item before the 1.0 declaration,
  not in U7 (gadget API 0.11). It is an addition to the UI vocabulary,
  which the API promise allows later. Cost, named in T7: at 0.x a
  vocabulary addition needs a new minor (rule R6c) that refuses every
  installed gadget until it is rebuilt, so it costs one more 0.x minor and
  a full rebuild of the bundled gadgets.

## Open for the item's plan

- Where the view's actions live in the tree (a property of the view's root
  or its collection) and how the footer merges them with the row's slots.
- Keyboard: which keys the view slots use, and that a row's own action
  always wins its slot.
- Accessibility text of a footer action that belongs to the view, not the
  row.
