---
title: "Let a text field report when typing has settled, for reactions too expensive to run on every key"
kind: feature
component: ui
horizon: someday
origin: discussion
tags: [gpui-rewrite, performance, ux]
---
# Let a text field report when typing has settled, for reactions too expensive to run on every key

No text input in the app is debounced today. `TextField` emits `TextFieldEvent::Changed` on every edit (`crates/torchsnap-ui/src/text/text_field.rs`), and every listener reacts at once: the console refilters every held record on the UI thread (`crates/torchsnap-app/src/windows/console/mod.rs`, the filter field's subscription), the launcher starts a new search and drops the running one, and settings fields only clear a problem note and commit on Enter or blur. The `Debounce` in `torchsnap-ui/src/loading/` is unrelated: it delays showing loading indicators.

If a reaction ever becomes too expensive to run on every key, a field could emit a second event, `Settled`, once nothing was typed for a configurable time: one timer task per field, restarted on every change. Listeners with expensive reactions subscribe to `Settled`, all others keep `Changed`. A debounce delays every reaction by its wait (typically 80 to 150 ms), so it is for reactions that cannot be made fast enough, not a default.

## Decisions

- 2026-12-02, Jakob, asqr round 151: keep this as a todo in case it is needed. Not for the launcher, which must react at once (it already drops a running search when the query changes). The console's text filter is the likely first user, if it stays slow after it was made faster.

## Revisit when

The console's text filter, after the allocation-free match of 2026-12-02, still takes more than a frame (about 8 ms) over a full ring of 50,000 records, or another text field gets a reaction that is too slow to run on every key.
