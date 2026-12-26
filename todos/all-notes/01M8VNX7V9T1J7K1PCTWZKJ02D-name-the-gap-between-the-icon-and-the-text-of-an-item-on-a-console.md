---
title: "Name the gap between the icon and the text of an item on a console record's field line"
kind: refactor
component: ui
status: needs-discussion
impact: low
origin: discussion
tags: [rendering, gpui-rewrite]
---
# Name the gap between the icon and the text of an item on a console record's field line

Two items on a console record's field line put a 12 px icon (`IconStep::Xs`) before their text, 4 px apart, and nothing ties the two gaps together:

- the thread item, `thread_item` in `crates/torchsnap-app/src/windows/console/rows.rs` (`.gap(Metrics::space(1.))`, since `21057993`);
- the detail chip, `detail_chip` in the same file (`.gap(px(4.))`).

Change one and the other keeps its old value. The gap needs one name that both use.

## Why it came up

The thread item first had `.gap(px(4.))`. The architecture test `gaps_paddings_and_margins_in_ui_and_app_do_not_grow` (`crates/torchsnap-architecture/tests/architecture/sizes.rs`) caps raw `px(<number>)` spacing in `torchsnap-ui` and `torchsnap-app` at 117 and refused the 118th. `Metrics::space(1.)` (`crates/torchsnap-ui/src/theme/metrics.rs`, four pixels per step) passes the test but only says "a step of the scale", not what the space is for. `Metrics` has no named spacing besides `window_margin`.

Jakob, 2026-12-02 (chat): a todo for it; `icon_gap` seems the wrong name, "weil es ja nicht der gap für jedes icon ist, sondern doch recht speziell".

## To decide

- **The name**, for this specific gap: the space between the marker icon and the text of an inline item on the console's field line, not the gap of every icon.
- **Where it lives.** It is specific to the console rows, which suggests a constant in `rows.rs` rather than a `Metrics` token. A constant for a gap needs no entry in `ALLOWED_SIZE_CONSTANTS`, since that rule looks only at names ending in `RADIUS`, `HEIGHT` or `SIZE` (checked on 2026-12-26). A `Metrics` token would be for a gap other windows share, and none does today (inferred from a search on 2026-12-02; `filter_pill` puts 6 px between a dot and a label, a different element).

## Done when

Both items read the one name, the raw `px(4.)` in `detail_chip` is gone, and `MAX_RAW_SPACING_SITES` in `sizes.rs` drops from 117 to 116 with it.
