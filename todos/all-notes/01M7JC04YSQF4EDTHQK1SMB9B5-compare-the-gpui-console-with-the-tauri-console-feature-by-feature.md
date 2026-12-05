---
title: "Compare the GPUI console with the Tauri console feature by feature"
kind: investigation
component: ui
horizon: next
origin: request
tags: [gpui-rewrite, ux, logging]
---
# Compare the GPUI console with the Tauri console feature by feature

Jakob reported it on 2026-11-16 from the Developer Tools window of the bundle built from gpui-rewrite 73c83442 (dark appearance, about 259 records after a start, two screenshots in the chat; the files were temporary screen captures and are not kept). After listing four problems he said "that is only what i quickly saw", so the console needs a full comparison rather than fixes for what he happened to notice.

## Context

The Tauri console is `src/devtools/` on `main` (`DevToolsPanel.tsx`, `DevToolsTabBar.tsx`, `console/`: `ConsoleToolbar.tsx`, `LogItemRow.tsx`, `TreeLogList.tsx`, `shortcuts`); the GPUI console is `crates/torchsnap-app/src/windows/console/`. Already seen in the code on 2026-11-16 and not yet covered by a step: the Tauri toolbar had a span filter pill (cyan) and a source dropdown labelled "All sources" / "<n> sources" (GPUI shows "8 selected"), a list/tree view mode (`viewMode`, `TreeLogList`), span rows with "running" badges and a play/stop icon, per-gadget coloured dots in the source column (`GADGET_COLORS`), "host" in italics, zebra rows (`bg-surface-inset/20`), and a duration slot of fixed width. Check each against the GPUI build, and look at both side by side with the same records (the Tauri 0.16 app is installed; run the GPUI bundle on a throw-away profile).

## Done when

Every difference is either fixed, filed as a step of the plan with what Tauri did and where, or listed as intentionally different with Jakob's decision.

## Relations

- Part of: [Bring the GPUI developer console up to the Tauri console](01M7JC04HEW5G7ZAZSX0EDRFJH-bring-the-gpui-developer-console-up-to-the-tauri-console.md)
