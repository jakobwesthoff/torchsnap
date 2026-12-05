---
title: "Animate the launcher preview in the welcome window"
kind: feature
component: ui
status: needs-discussion
tags: [ux]
---
# Animate the launcher preview in the welcome window

The first page of the welcome window shows a still picture of the launcher (`crates/torchsnap-app/src/windows/welcome/preview.rs`): the query "gho", two results with the matched letters highlighted, Snappy on top. It is built from the launcher's own parts (`Card`, `SearchRow`, `ResultRow`, `LauncherMascot`) and fades in with the page (`fade_step` in `pages.rs`). The maintainer wants it animated later; for 0.12.0 the still picture was enough (decided 2026-09-24 after testing the first welcome window).

## Starting point

torchsnap-web had an animated version in its hero and removed it in
commit `1e02fd0` ("Drop the launcher React island, render the hero
statically") because it distracted there. Its files, retrievable with
`git show 1e02fd0^:<path>` in torchsnap-web:

- `web/src/launcher/useScriptedDemo.ts`: types each query letter by
  letter (80 to 140 ms per letter), waits 3 s, clears, moves on;
  keeps the first frame for `prefers-reduced-motion: reduce`.
- `web/src/launcher/scenarios.ts`: four queries, `gho`, `zen`, a URL
  and a bang search (`pulp fiction !g`).
- `web/src/launcher/candidates.ts`, `match.ts`: the canned results and
  a fuzzy matcher for them.
- `web/src/launcher/DemoLauncher.tsx`: the card.

## To decide

- Storyboard: which queries, how many, and whether the results change
  while typing or only at the end.
- The preview already uses the app's real launcher components, so the web
  demo code would serve as a script (queries and timing), not as code to
  reuse.
- Reduced motion keeps the still picture; `reduce_motion` is read from the
  platform (`crates/torchsnap-ui/src/theme/mod.rs`) and the welcome pages
  already honour it.
