---
title: "Title the last welcome page \"Almost set\" when the shortcut failed"
kind: improvement
component: ui
origin: request
tags: [gpui-rewrite, ux]
---
# Title the last welcome page "Almost set" when the shortcut failed

Jakob's decision (asqr 2026-11-18): when the chosen shortcut could not be registered, the last welcome page is headed "Almost set" instead of "You're set". The problem text in red, the primary "Go back to choose another shortcut" and "Open the launcher" below stay unchanged.

## Current state

`crates/torchsnap-app/src/windows/welcome/pages.rs`: `Page::Done` has the fixed heading "You're set" (line 19), also used in the page announcement for VoiceOver ("Page 4 of 4: You're set", test around line 108). Reference `welcome-done-problem-{light,dark}.png` shows the problem case.

## Done when

The heading and the announcement read "Almost set" only in the problem case, tests pin both, the problem references are re-recorded, and the CHANGELOG entry of the welcome window mentions it.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
