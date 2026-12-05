---
title: "Colour the console's level filter pills by level"
kind: bug
component: ui
horizon: next
origin: request
tags: [gpui-rewrite, ux]
---
# Colour the console's level filter pills by level

Jakob reported it on 2026-11-16 from the Developer Tools window of the bundle built from gpui-rewrite 73c83442 (dark appearance, about 259 records after a start, two screenshots in the chat; the files were temporary screen captures and are not kept). In the toolbar, the active level pills Error, Warn, Info and Debug are all drawn in the accent orange; Jakob: "you removed the colored buttons for selection at the matching the level colors". The rows themselves already use level colours (blue INFO, grey DEBUG, the left border).

## Problem

Read in the code (2026-11-16): the console builds its pills with `torchsnap_ui::controls::FilterPill` (`console/mod.rs`, `LEVELS.map` in `ConsoleWindow::render`), and `FilterPill` paints every active pill with `palette.accent` (`crates/torchsnap-ui/src/controls/filter_pill.rs`, border accent at 50 %, fill at 10 %, text accent). The Tauri pills (`src/devtools/console/ConsoleToolbar.tsx`, `levelStyles`) had a colour per level: error red (`bg-red-500/15 border-red-500/30`, text red-400, dot red-500), warn amber, info blue, debug grey (text tertiary), trace light grey (text muted); each pill had a 6 px coloured dot before the label, the label uppercase at 10 px semibold with wide tracking, the count after it, and an inactive pill was transparent with the border colour at 50 % opacity. The GPUI pills also have no dot and no uppercase.

## Suggested fix

Give `FilterPill` a tint (a palette colour) with the accent as default, and pass the level colour the rows already use (`level_color` in `console/rows.rs`) for each level pill; add the dot. Keep the contrast checks of the palette tests for the new colours in light and dark. Update the console visual references.

## Relations

- Part of: [Bring the GPUI developer console up to the Tauri console](01M7JC04HEW5G7ZAZSX0EDRFJH-bring-the-gpui-developer-console-up-to-the-tauri-console.md)
