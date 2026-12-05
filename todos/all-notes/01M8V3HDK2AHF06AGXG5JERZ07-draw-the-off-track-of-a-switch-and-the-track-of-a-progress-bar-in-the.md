---
title: "Draw the off track of a switch and the track of a progress bar in the track colour"
kind: improvement
component: ui
origin: discussion
tags: [rendering, gpui-rewrite, ux, accessibility]
---
# Draw the off track of a switch and the track of a progress bar in the track colour

The slider's unfilled track uses the theme's `track` colour since `94a386d8` (neutral step 8: #bbbbbb light, #606060 dark). The switch's off track and the progress bar's track still use `active` (neutral step 4 light, step 5 dark) and almost vanish on the surface in the light theme (1.19:1). Jakob decided that all three controls share one track colour.

## Decisions

- 2026-12-02, Jakob, asqr round 144: track the switch and the progress bar in a todo of their own and align them with the slider.
- 2026-12-02, Jakob, asqr round 148, after preview sheets at steps 4 to 8: switch off track step 8, progress track step 8, "dann machen wir einfach alles einheitlich". No extra thumb edge on the switch.

## Consequences known from the preview (2026-12-02)

- Switch off track against the surface: 1.87 light, 2.80 dark (today 1.19 and 1.35). The white thumb against the track: 1.92 light, 6.29 dark.
- Progress bar fill against the track drops: light 2.42 to 1.55, dark 4.38 to 2.12. Accepted with the decision for one colour.

## To do

- Switch off track and progress track use `Colors::track`; pin the colours in tests; update the switch and progress references (and any sheet showing them, such as `shared-states-*`); CHANGELOG `Changed`.
