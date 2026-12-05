---
title: "Show a card with its surface, border or shadow in the card story"
kind: improvement
component: ui
origin: review
tags: [rendering, gpui-rewrite, testing]
---
# Show a card with its surface, border or shadow in the card story

The `components-card` picture shows only the text "2 + 2 = 4". No card surface, border or shadow can be seen, in either theme, so the picture does not show what a card looks like. `card-empty` and `card-with-rows` do show a border or shadow. Severity: polish, confidence likely. Not compared on Linux.

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified this finding on the crop) and decided in asqr round 106 the same day.

## What the code shows (read 2026-12-01)

- The story is `card_story` in `crates/torchsnap-ui/tests/visual/stories/components.rs`: `drawn(card(text("2 + 2 = 4")))`.
- The kit's `card` (`gadgets/ui-kit/src/components/frames.rs`) is a frame with the look `selection_edge()`: a clear 2 px left border that turns into the accent bar, and the selection fill, only while the frame is selected. In its base state it has no fill, border or shadow of its own. So the story shows exactly what the component draws when it is not selected; the surface comes from whatever holds the card (the launcher card, the settings page).
- Open: is that the intended look of the kit's card, or should the card draw a surface of its own? The story can show the card selected next to the unselected one, or inside a container that gives it a surface, whichever the kit's design says.

## To find out

Whether only the story hides the card (then change the story to show the states a card has, selected and not, on a surface) or the component should draw its own surface.

## Evidence

- [R14, the card story](_assets/01M8RP3EDZZP1M13SN8GHWSCWY-show-a-card-with-its-surface-border-or-shadow-in-the-card-story/R14.png) and [the whole picture](_assets/01M8RP3EDZZP1M13SN8GHWSCWY-show-a-card-with-its-surface-border-or-shadow-in-the-card-story/R14-full.png) (`components-card-light.png`).

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen); no note.
