---
title: "Add a second list-with-detail story that renders the list at a realistic width"
kind: improvement
component: ui
origin: review
tags: [rendering, gpui-rewrite, testing]
---
# Add a second list-with-detail story that renders the list at a realistic width

In `components-list-with-detail-light` the list column is so narrow that the title and subtitle shrink to "carg..." and "Copie..." while the "2 KB" and "Pinned" badge keep their full width. The text that identifies the entry is cut to a few letters in favour of secondary data. Severity: polish, confidence unsure: the story is narrow on purpose, and in the launcher the column is wider. Not compared on Linux.

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified this finding on the crop) and decided in asqr round 106 the same day.

## What the code shows (read 2026-12-01)

- The story is `list_with_detail_story` in `crates/torchsnap-ui/tests/visual/stories/components.rs`: two entries ("cargo test", "cargo build") and a detail with a text, a divider and facts, drawn by `list_with_detail(ListWithDetail::new(List::new("history", ...), Some(detail)))` from `gadgets/ui-kit/src/components/list_with_detail.rs`. The list takes a share of the width (`Share::TwoFifths` is 0.4 there) of the story's frame, which is narrow, so the entry text gets only a few characters.
- Whether the entry should shrink its trailing data before its own title, as the picture suggests, was not checked; the entries come from the `entry` helper of the same stories file with `EntrySize::Single`.

## Proposal

Jakob's direction: keep this story as the tight case and add a second story that renders the list at a realistic width, so the pictures show how an entry reads at the width the launcher gives it. Name it next to the first (for example "list with detail, wide"), light and dark references. If the wide picture still shows the identifying text cut in favour of the badge, file that on its own.

## Evidence

- [R17, the cut titles](_assets/01M8RP3EK460FNGH004EY3AM10-add-a-second-list-with-detail-story-that-renders-the-list-at-a/R17.png) and [the whole picture](_assets/01M8RP3EK460FNGH004EY3AM10-add-a-second-list-with-detail-story-that-renders-the-list-at-a/R17-full.png) (`components-list-with-detail-light.png`).

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen). His note: "zweite story dazu die eine realistische breite rendered"
