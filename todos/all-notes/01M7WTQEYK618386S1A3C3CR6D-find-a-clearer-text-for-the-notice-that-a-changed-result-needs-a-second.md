---
title: "Find a clearer text for the notice that a changed result needs a second press"
kind: improvement
component: ui
status: needs-discussion
origin: request
tags: [ux, gpui-rewrite]
---
# Find a clearer text for the notice that a changed result needs a second press

When a result row or the inline view changed less than 400 ms before Enter or a slot key, the launcher does not run the action and shows the footer text "Changed, press again" (the dwell rule of the gadget rebuild). The maintainer finds that text not very self-explanatory and wants to discuss it again later (2026-11-20). Until then both cases use this text.

## What the text has to say

The user pressed Enter or a slot key, but the entry under the selection changed just before, so nothing ran; pressing again runs the entry now shown. It appears in the launcher's footer message line and is read by VoiceOver.

## Where it lives

- Rows: step R3 builds the refresh and the dwell rule for rows (the R3 todo and its plan in the GPUI rewrite logbook).
- The inline view: step U3 uses the same text (decided 2026-11-20).

## Decisions

- 2026-11-20, maintainer: the text is the same for rows and the inline view; for now it stays "Changed, press again"; the wording itself is to be discussed again.

## Relations

- Relates to: [Add async work and subscriptions at gadget scope and remove the blocking imports](01M7V7SY82HR2026EYVXNQ19X6-add-async-work-and-subscriptions-at-gadget-scope-and-remove-the.md), builds the rule for rows
- Relates to: [Show a gadget-drawn inline view above the results and give the calculator its answer back](01M7V7W0VK9W001NX91FQWVQM6-show-a-gadget-drawn-inline-view-above-the-results-and-give-the.md), uses the same text
