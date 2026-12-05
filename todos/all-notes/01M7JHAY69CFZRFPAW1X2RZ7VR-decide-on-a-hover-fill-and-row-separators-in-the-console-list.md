---
title: "Decide on a hover fill and row separators in the console list"
kind: investigation
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, ux]
---
# Decide on a hover fill and row separators in the console list

Found on 2026-11-16 by the rw-console package in its code comparison of the GPUI console with the Tauri console (`src/devtools/` on `main`; table in the rewrite logbook `plans/rw-console-log.md`). Since rows now wrap their messages and fields onto several lines (rw-console, 9e457c14), neighbouring records separate less clearly. The Tauri console had zebra rows and a hover fill (`hover:bg-surface-hover/50`, `bg-surface-inset/20` on even rows). Options proposed: a hover fill plus a hairline between rows (the rw-console agent's suggestion), zebra rows, or nothing. A taste call for Jakob.

## Relations

- Part of: [Rework the GPUI developer console's layout and keys](01M7JC04HEW5G7ZAZSX0EDRFJH-rework-the-gpui-developer-consoles-layout-and-keys.md)
