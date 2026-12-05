---
title: "Decide whether the launcher notice reuses the ui Banner"
kind: refactor
component: ui
status: needs-discussion
origin: discussion
tags: [gpui-rewrite]
---
# Decide whether the launcher notice reuses the ui Banner

The hardening of `torchsnap-ui` (ADR 0098) moved every part of Jakob's selected scope into the crate except one: the todo asked to reuse the ui `Banner` for `LauncherNotice` (`crates/torchsnap-app/src/shared/launcher_parts/launcher_notice.rs`). It was left as it is because the two do not match, and Jakob was away, so the lead of the work package ruled that the launcher's look does not change without him.

## What differs

`Banner` (`crates/torchsnap-ui/src/layout/banner.rs`) is a rounded box (8 px) with a full 1 px border, a 10 % tint fill, 14/20 text in the primary colour, a round info icon, a text-link action and an icon-only dismiss; the message wraps and the box is at least 40 pt high. `LauncherNotice` is a flat bar: a divider below only, no fill, 12/16 text in the error colour, a warning triangle, two small text `Button`s ("Gadget settings", "Dismiss") and a message cut to one line, 33 pt high. The launcher sizes its card from `LauncherNotice::HEIGHT`, and its tests find the notice by the selectors `gadget-notice`, `gadget-notice-open` and `gadget-notice-dismiss` (`windows/launcher/mod.rs`). No reference image shows the notice.

## Options

- Keep `LauncherNotice` as a domain-worded component built on ui parts. Nothing to do; close this todo.
- Give `Banner` a flat style, a compact size, a text colour, an icon override and a button kind (five options that only this caller uses), then render the notice through it with unchanged pixels. Needs a story and a reference for the notice first, since none pins its look.
- Adopt `Banner` as it is: the notice becomes a 40 pt rounded bar with an icon dismiss, and the card height, the three selectors and the geometry tests change.

Decide which, then do it or close the todo.
