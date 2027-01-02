---
title: "Let a gadget give a button in its view a keyboard shortcut"
kind: feature
component: gadget-host
status: needs-discussion
origin: discussion
tags: [api-design, ux]
---
# Let a gadget give a button in its view a keyboard shortcut

A gadget can put buttons such as "New Note", "Refresh" or "Go to parent folder" into its view, above or beside a list. From the list the user reaches them only with Tab and then Return, or with the mouse. A gadget should be able to give such a button a key of its own, for example Cmd+N for "New Note", that runs it from anywhere in the view.

## Goal

One key press runs the button while the focus is in the search field or in the list. The key does the same whatever row is selected.

## Decisions

- 2027-01-02: an action that belongs to the view and not to a row is a button with a shortcut. This replaces the decision of 2026-11-21, by which the view would fill the action slots that the selected row leaves empty. Two reasons: a slot has a fixed meaning (ADR 10), so "Refresh" fits none of them, and the same key would do different things from row to row.
- 2027-01-02: the 1.0 declaration of the gadget API does not wait for this. It is an addition, which the API promise allows later.

## Open questions

- Where the key is shown: on the button, in the footer, or both. The footer already shows the actions of the selection on one line and puts what does not fit into a list (ADR 11).
- Which keys a gadget may take. The keys of the slots (ADR 10), of the search field and of the launcher (ADR 80) belong to the host, and ADR 125 says that a gadget can't change the keys' jobs in a view. What happens with a key that is taken, or that two buttons of one view name?
- How a gadget names a key for macOS and Linux, such as Cmd+N and Ctrl+N.
- While a dialog of the view is open, the keys of the buttons behind it must run nothing. A disabled button's key runs nothing either.
- Whether any actionable can have a key, or only a button. A row of a list probably not.
- What a screen reader says for the key.
- Whether it also holds for a view on a settings page (ADR 30).

## Relations

- Relates to: [Work out how a gadget view could put its own content into the launcher's footer bar](01M8VQYVHEXQCNHJ6NJKVTN91T-work-out-how-a-gadget-view-could-put-its-own-content-into-the-launchers.md), both would share the room in the footer
