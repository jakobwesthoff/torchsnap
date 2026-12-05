---
title: "Show the console record fields dimmed below the message"
kind: improvement
component: ui
origin: request
tags: [gpui-rewrite, ux, logging]
---
# Show the console record fields dimmed below the message

Jakob reported it on 2026-11-17 in his checks of the release bundle built from gpui-rewrite (asqr 01M7MNTJ8E9CCWDS36KMPTW609, answered 13:22). In the Developer Tools console the attribute fields under a record's message use the same style as the message itself; he expected them dimmed or otherwise set apart ("wollten wir die attribute unter der nachricht nicht dimmed oder anders darstellen?").

## Where

`crates/torchsnap-app/src/windows/console/rows.rs` draws the record rows. Jakob decided on 2026-11-16 (asqr 01M7JCYVE967VP2PWKBEGNEGWW) that field keys and values use existing palette tones; the fields are now in the message's tone.

## Suggested change

Draw field keys and values in the muted text tone (keys perhaps one step dimmer than values), smaller or not, keeping the contrast above WCAG for small text (see the review todo on muted text contrast, 01M7MPM1F2ACF2B2FRDMRWFQMS). Update the console visual references.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
