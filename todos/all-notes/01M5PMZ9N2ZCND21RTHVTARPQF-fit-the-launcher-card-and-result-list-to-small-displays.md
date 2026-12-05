---
title: "Fit the launcher card and result list to small displays"
kind: improvement
component: ui
status: blocked
origin: discussion
tags: [ux]
---
# Fit the launcher card and result list to small displays

On displays less than about 900 logical pixels high the launcher's result list used to be cut off at the bottom: the Tauri window had a fixed size and the card a fixed offset and maximum height, whatever room the window really had (measured on GNOME, 2026-10-24, tables below). The GPUI launcher fits its card and its result list to the work area. What remains is the same fit for gadget views, which the GPUI launcher does not show yet (it answers a gadget view with the "view is not available" footer, ADR 0078), so this waits on the gadget UI design.

## Decisions

- 2026-10-24: keep the fixed-size window on Linux (no maximized window) and adapt the page instead.
- 2026-10-24: when not all rows fit, cap the list to the room there is and let the rest scroll, on all platforms. This holds for gadget views as well, such as the emoji grid. Rejected: showing fewer results with no way to reach the others.
- 2026-10-24: not now. The maintainer: it "hört sich nämlich gar nicht so unkompliziert an, weil es auch Gadgets und die Art, wie die Rendern und so weiter betrifft, da müssen wir uns definitiv über die API Gedanken machen und wie wir diese Informationen, die da zur Verfügung steht, überhaupt in die UI transportieren und dann auch zu den Gadget-Renderern wie Emoji und so weiter."
- 2026-11-16: the GPUI launcher does this for the result list: `placement.rs` clamps the card to the work area (16 pt bottom margin, headroom above), `rows_that_fit` lowers the visible rows from 8 to what fits (at least 1), the rest scrolls, page keys move by the visible rows. Still open: gadget views (inline and full), which assumed the full 448 px in the React launcher; the React launcher is gone.
- Related work, separate from this todo: the 64 px shadow pad above the card is gone on every platform (ADR 0071, main 3cbc82e3), and placing the card at 25 % of the monitor's work area instead of the full monitor was decided on 2026-10-24 (on Wayland the compositor places the window, so nothing changes there). The measurements below were taken before both; recompute the cut-off figures before building this.

## Open questions

- What do gadget views get from the GPUI launcher: a maximum height through the view API, or only a scrolling container around them? The emoji grid assumed 448 px (449 px with its search bar, measured on GNOME). How does keyboard selection keep the selected cell or row visible when a view scrolls? These are questions of the gadget UI design.

## Measurements of the Tauri launcher (GNOME, Raspberry Pi 5 testbed, headless sessions, 2026-10-24)

Work area is the monitor minus GNOME's 35 px top bar; "cut" is how much of the card lies outside the visible window.

| Monitor (logical) | Empty | `:fire` grid | 8-row list | What Mutter does |
|---|---|---|---|---|
| 1920 x 1080 | ok | ok | ok | centres the window |
| 1440 x 900 | ok | ok | ok | centres the window |
| 1366 x 768 | ok | ok | cut 63 px | shortens the window to the work area |
| 1280 x 800 | ok | ok | cut 31 px | shortens the window |
| 1280 x 720 (also 2560 x 1440 at scale 2) | ok | cut 10 px | cut 111 px | shortens the window |
| 1024 x 768 | ok | ok | cut 63 px | maximizes the window |
| 960 x 540 (1920 x 1080 at scale 2) | ok | cut 190 px | cut 291 px, 3 to 4 of 8 rows visible | maximizes the window |

The search field and the empty launcher are fully visible everywhere; the window never ends up under the top bar or on another monitor. Further findings:

- When the window is taller than the work area, Mutter shortens it on every show after the first and puts it at the top of the work area; the card stays 245.9 px below that top, so its lower part is outside.
- When the window covers about 75 % or more of the work area in both directions, Mutter maximizes it; the page still places the card 245.9 px below the top with the same maximum height.
- On the first show after the app starts, Mutter does not shorten the window: on work areas under 860 px it sticks out below the screen (1280 x 720: window from y 77 to 937 on a 720 px monitor). From the second show on the shortening applies.
- Two monitors (1280 x 720 and 1920 x 1080) with the pointer on the small one: the window stays there at full size and is cut like on a single 1280 x 720 monitor.
- On small displays the search field sits at 35 to 43 % of the screen height instead of about 25 %.

## Rows that fit in the Tauri launcher (computed, not measured)

From a layout model checked against the GNOME measurements above (analysis of 2026-10-24): full rows of 8 that fit on GNOME with the old 245.9 px offset were 6 at 1024 x 768, 6 at 1280 x 720, 7 at 1280 x 800 and 6 at 1366 x 768; with the 181.9 px offset of 3cbc82e3 8, 7, 8 and 8 (at 1366 x 768 the card ends 1 px above the screen edge, part of its bottom shadow outside; not yet checked on screen). On macOS, with the card at 25 % of the full monitor, 8 rows fit at every common size except 7 at 1280 x 720. So capping and scrolling matters mainly below about 800 logical pixels, for scaled 4K setups such as 1920 x 1080 at scale 2, and for gadget views taller than the list.

## Tests to plan

Once gadget views exist in the GPUI launcher: a full gadget view and an inline view above a capped list under each room size the cap can hit (full 8 rows, a partial row, less than the empty card), and keyboard selection scrolling the selected row or grid cell into view. The result list itself is covered by the placement and `rows_that_fit` tests of the GPUI launcher.

## Relations

- Blocked by: the gadget UI design (how gadgets provide UI without a WebView)
