---
title: "Decide on a colour dot per gadget in the console's source column"
kind: investigation
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, ux, logging]
---
# Decide on a colour dot per gadget in the console's source column

Found on 2026-11-16 by the rw-console package in its code comparison of the GPUI console with the Tauri console (`src/devtools/` on `main`; table in the rewrite logbook `plans/rw-console-log.md`). The Tauri console drew a small dot in a per-gadget colour before the source name (`LogItemRow.tsx`, `GADGET_COLORS[gadgetColorIndex(gadgetId)]`), so the eye can follow one gadget's records down the list. The GPUI console has no dot. It needs about 16 theme tokens checked for contrast in light and dark. Jakob gave the console a free hand (parity not required); this is a taste call for him. The rw-console agent recommends yes.

## Options

- Add the dot (palette tokens, a stable hash of the gadget id to an index, also in the source select).
- Leave it out.

## Relations

- Part of: [Rework the GPUI developer console's layout and keys](01M7JC04HEW5G7ZAZSX0EDRFJH-rework-the-gpui-developer-consoles-layout-and-keys.md)
