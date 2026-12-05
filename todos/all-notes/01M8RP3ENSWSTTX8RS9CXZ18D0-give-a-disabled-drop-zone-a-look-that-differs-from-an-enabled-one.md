---
title: "Give a disabled drop zone a look that differs from an enabled one"
kind: improvement
component: ui
origin: review
tags: [rendering, gpui-rewrite, ux, accessibility]
---
# Give a disabled drop zone a look that differs from an enabled one

The disabled drop zone in `drop-zone-disabled-light` is pixel-identical to the default one (the lead checked the top 160 px in both themes): the same dashed border and the same full-contrast text. Other disabled controls (button, filter pill, confirm button) are dimmed, so a disabled drop zone gives no visual cue. Severity: polish, confidence unsure: the story supplies the full-contrast child text itself, so only the border could signal the state, and the real use may dim the whole page. Not compared on Linux.

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified this finding on the crop) and decided in asqr round 106 the same day.

## What the code shows (read 2026-12-01)

- `crates/torchsnap-ui/src/controls/drop_zone.rs` is the control. The doc of `crates/torchsnap-ui/tests/visual/stories/shared_states.rs` says plainly: "`Row` and `DropZone` have no disabled look, so only their accessibility tests can catch them." The story `drop_zone_disabled` is in `crates/torchsnap-ui/tests/visual/stories/containers.rs`.
- Where a disabled drop zone occurs in the app was not checked. The lead's recommendation was to find that first and decide the look afterwards.

## To find out

Where the app disables a drop zone (the gadget install zone while an install runs, if at all), whether that screen dims itself, and then what the control should show: a dimmed border and text, or nothing because the surrounding page already does. Keep the accessibility behaviour as it is.

## Evidence

- [R18, the disabled drop zone](_assets/01M8RP3ENSWSTTX8RS9CXZ18D0-give-a-disabled-drop-zone-a-look-that-differs-from-an-enabled-one/R18.png) and [the whole picture](_assets/01M8RP3ENSWSTTX8RS9CXZ18D0-give-a-disabled-drop-zone-a-look-that-differs-from-an-enabled-one/R18-full.png) (`drop-zone-disabled-light.png`).

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen); no note.
