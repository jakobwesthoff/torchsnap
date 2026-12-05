---
title: "Align the status line of a gadget view item with the title and buttons of its card"
kind: improvement
component: ui
origin: review
tags: [rendering, gpui-rewrite, ux]
---
# Align the status line of a gadget view item with the title and buttons of its card

In `settings-gadget-page-view-item-message-light` (and every `settings-gadget-page-view-item-*` picture, dark twins too), the status line "42 notes, last compacted yesterday" of the Housekeeping card starts about 16 px further right than the card title "Housekeeping" and the Compact and Export buttons below it, so the left edges of the card content do not line up. Severity: polish, sure. Linux shows the same (checked by the lead).

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified this finding on the crop) and decided in asqr round 106 the same day.

## Likely cause (read in the code, 2026-12-01, not checked against a picture)

This belongs to the placement question of the statistics todo `01M8RJCZ0ZKC2597X0SDG8XS55-find-out-why-the-statistics-on-a-settings-page-sit-without-padding-and.md`: the view decides the spacing inside its tree and the settings page decides the container. The kit's `status_line` pads itself by 16 px while `facts` carries no padding (`gadgets/ui-kit/src/components/facts.rs`), and the settings page pushes a view or stats tree into the section as it is, next to host `Row`s that bring the row inset (`stats_elements` and the view item in `crates/torchsnap-app/src/windows/settings/page_view.rs`). The prototype pictures of that todo show the view item as well.

Decide it together with that todo, or after it: the same inset has to come out of whichever option is chosen there.

## Done when

- Title, status line and buttons of a view item share one left edge in both themes.
- The reference `settings-gadget-page-view-item-*` pictures show it, Linux and macOS.

## Evidence

- [R04, the card's left edges](_assets/01M8RP3DW2WAW428VQTWHNY7KR-align-the-status-line-of-a-gadget-view-item-with-the-title-and-buttons/R04.png) and [the whole picture](_assets/01M8RP3DW2WAW428VQTWHNY7KR-align-the-status-line-of-a-gadget-view-item-with-the-title-and-buttons/R04-full.png) (`settings-gadget-page-view-item-message-light.png`).

## Relations

- Relates to: [Find out why the statistics on a settings page sit without padding and in the wrong fonts](01M8RJCZ0ZKC2597X0SDG8XS55-find-out-why-the-statistics-on-a-settings-page-sit-without-padding-and.md)

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen), with the link to the statistics todo; no note.
