---
title: "Define the Escape rule for gadget views the launcher opens"
kind: improvement
component: ui
status: needs-discussion
tags: [ux]
---
# Define the Escape rule for gadget views the launcher opens

When the launcher shows a gadget view (a custom view returned by `PostAction::ShowCustomUI`, or an inline view), Escape has to do the right thing for how the view was opened. The Tauri launcher got this wrong: Escape always left the view, cleared the query too, and with an empty query left the launcher open and empty. The GPUI launcher shows no gadget views at all today (`ShowCustomUI` becomes `PostAction::ViewUnavailable`, ADR 0078), so the bug is gone with the React code, but the rule is still the requirement for any design that brings views back.

## Required behavior

Three Escape cases for views activated by execute or by a global shortcut:

1. **Query non-empty**: clear the query, stay in the gadget view.
2. **Query empty, activated by a shortcut**: dismiss the launcher (there is no prior launcher state to return to).
3. **Query empty, activated by execute**: go back to the launcher with the previous query and selection restored (the user was looking at search results and opened the gadget from there).

For views activated by a prefix (none of the existing gadgets):

1. **Query non-empty**: clear the query, stay in the gadget view.
2. **Query empty**: go back to the normal launcher (remove the prefix).

## What the design has to settle

- A gadget view needs a "clear query, stay in view" action next to "go back", which always exits.
- The view or the launcher needs to know the activation mode (shortcut, execute or prefix) to choose between dismiss and restore on exit.
- Case 3 needs a snapshot of the launcher state before the view opens (query, results, selected index), which is the todo linked below.
- Prefix-activated views have different Escape semantics than execute-activated ones; the solution has to accommodate both.

## Relations

- Depends on: [Restore the launcher state after an execute-triggered custom UI closes](01KMPDCMJ1W94GTCNK8VWN8T4S-restore-the-launcher-state-after-an-execute-triggered-custom-ui-closes.md), needed to restore the launcher state in case 3.
- Blocked by: the gadget UI design (how gadgets provide UI without a WebView)
