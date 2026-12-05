---
title: "Keep Tab inside the overlay of a gadget view"
kind: bug
component: ui
origin: implementation
tags: [gpui-rewrite, accessibility]
---
# Keep Tab inside the overlay of a gadget view

Found on 2026-11-28 while building the kit dialog (`92b29631`). While a gadget view shows an `overlay` (the kit's `dialog`), Tab and Shift+Tab are not confined to it: the launcher card's `FocusTrap` walks every focusable stop of the card, so focus leaves the dialog for the search field, the view behind the scrim or the footer. The spec promises that an overlay "keeps focus inside". Read in the code, not reproduced in the running app.

## Problem

The renderer's keyboard (`crates/torchsnap-ui/src/primitive/stops.rs`, `tab_stops`) already returns only the overlay's stops while one is open, but Tab in the launcher is GPUI's own `focus_next` over the tracked focus handles in paint order (`crates/torchsnap-ui/src/overlay/focus_trap.rs`), not that list. The host's own confirmation avoids it by handling `FocusNext` and `FocusPrev` in its wrapper (`crates/torchsnap-app/src/windows/launcher/confirm.rs`), which a gadget's overlay does not have.

## Impact

A keyboard user leaves a modal dialog by Tab, and Return then acts on whatever got the focus behind it. A screen reader user is affected the same way (see also the hidden-behind rule for overlays in the 2026-11-28 primitives review, finding S3, in the rewrite logbook's `design/primitives-review/ledger.md`).

## Suggested fix

While a view's tree shows an overlay, the launcher handles `FocusNext`/`FocusPrev` itself and moves only among the overlay's stops (the keyboard's `tab_stops`), as the host confirmation does, or the overlay element traps focus within its own frame. One rule for the host confirmation and a gadget's overlay. Test: a view with a kit dialog over a list; Tab from the dialog's buttons stays on them.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
