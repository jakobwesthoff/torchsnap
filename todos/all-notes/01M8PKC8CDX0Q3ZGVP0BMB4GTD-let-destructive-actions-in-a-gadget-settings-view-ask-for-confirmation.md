---
title: "Let destructive actions in a gadget settings view ask for confirmation"
kind: feature
component: ui
horizon: someday
origin: discussion
tags: [gpui-rewrite, api-design, ux]
---
# Let destructive actions in a gadget settings view ask for confirmation

An action that a gadget's view marks destructive asks for confirmation in the launcher: the launcher builds a dialog from host strings, `<label>: <title>?` with Cancel and the action (`crates/torchsnap-app/src/windows/launcher/confirm.rs`, drawn over the launcher's card). The `view` item on a gadget settings page (built in `f273b128`, ADR 0015) asks for no confirmation: a button marked destructive runs at once. ADR 0015 lists it under Consequences. Jakob decided in asqr round 99 (2026-11-30) to record the gap and not build it until a gadget needs it.

## Proposal

Ask in the settings page as the launcher does. The confirmation is the launcher's own code, tied to `Launcher` and its card; the page needs a dialog of its own in the settings window, built from the same host strings so a gadget never shapes it, with the same keys (focus on the action's button, Tab and the arrows between the two, Escape cancels, a repeat of Return or Space dropped), and the setting `launcher.confirm_destructive` applying or not to the page, to be decided with it. The part both sides can share is the dialog's content (`Dialog` from the kit's components) and the answer handling, which `confirm.rs` couples to the launcher entity.

## Done when

- A destructive action in a settings view asks first, in tests for each answer and key, and a screenshot of the dialog.
- ADR 0015 and the guide say so.

## Decisions

- Jakob, asqr round 99, 2026-11-30: file it as a gap; build it when a gadget's settings view needs it.

## Revisit when

A gadget's settings view needs it.

## Relations

- Relates to: [Allow inputs inside a view item of a gadget settings page](01M8MK5BKE7DCDH40EPYTRNB88-allow-inputs-inside-a-view-item-of-a-gadget-settings-page.md), the other follow-up of the first `view` item
