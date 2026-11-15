---
title: "Keep the launcher at parity with seasonal mascots and the overlay"
kind: feature
component: frontend
status: blocked
origin: discussion
tags: [gpui-rewrite, ux]
---
# Keep the launcher at parity with seasonal mascots and the overlay

The experiment launcher (`crates/torchsnap-gpui`, d6f4e7f9) renders the 0.16.0 launcher in GPUI but lacks the seasonal mascot logic, live settings, the info overlay and several integrations. This step brings it to parity with the React launcher on the new architecture. Jakob confirmed: seasonal mascots fully ported, mascot overlay ported, mascot files in `assets/mascot/` (mascot export retargeted in `../torchsnap-mascot`, X3, in the sibling repository), launcher stays an Accessory app. The launcher analysis with `path:line` citations is `LOG/plans/launcher-analysis.md`, the gap research `LOG/plans/rewrite-research-launcher.md`. LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; PKG, ARCH, REL, DOCS are the plan files named in the plan todo.

## Scope

- L1 seasonal mascot draw in core (`crates/torchsnap-core/src/mascot/`): holidays (Easter by the Gregorian algorithm, Good Friday to Easter Monday over three years, Halloween, Christmas, New Year), moon phase and astronomy, night and twilight from the system time zone and the coordinate table, the condition registry, pools per occasion from `group`, `occasions` and `occasions.json`, the two-layer draw with the draw record. Pure functions with injected time, zone, random source and data. Port the tests of `selection`, `variants`, `conditions`, `holidays`, `fullMoon`, `nighttime` (about 1,100 lines) with the same walk order and random calls so shares stay what they are. A property test that every occasion names a registered condition and a known group; time-zone lookup on macOS with UTC and unknown-zone fallback (19:00 to 06:00). Data stays where it is until the removal step moves it (ledger: X4 moves to the removal wave, L1 reads in place).
- L2 lifecycle, overlay, live settings: the launcher draws through L1 with live settings from `SettingsModel` (`mascotMode`, `randomMascots`, `showNsfwMascots`, the Appearance page's three-way choice Off, Full, Sidekick), an NSFW variant on screen is replaced at once when the setting turns off, the file size is chosen for the screen the window opens on, the double-click info overlay with the `alt` text and a 3 s fade honouring Reduce Motion. The dev-only mascot debug panel is not ported (separate todo).
- L3 integration and test parity: post actions `ShowSettings`, `OpenSettings`, `ShowDevtools` open windows through the registry (today they only print to stderr); the "Developer Tools" entry follows the console setting; the footer error shows its full text as a tooltip and says "view not available yet" when a gadget asks for a custom view (decided by Claude, for review); the hover gate (selection follows the pointer only after a real move); the icon cache key gains the scale factor; the welcome hook for the launcher shortcut routes through `HostServices`; missing tests (success dismisses, hide clears the error, a lone modifier keeps it, a superseded search is ignored in the real pump, control replies); `LauncherModel` for the window plus a process-wide `LauncherSession` (hide keeps the query, dismiss clears it, `set_query` without a window writes the session); an app and a settings pane show in the result list through platform discovery.
- Doc notes: `seasonal-mascots`, `mascot-info-overlay`, `launcher-live-settings`, the gadget-views note (which gadgets lose what).

## Done when

ARCH 9.1 for the launcher; the mascot tests of the launcher research that are not core tests (lifecycle, NSFW replacement, mirror at decode, headroom holds every mascot of `mascots.json`) pass; ported tables pass. One app run for double click and fade by hand (person). Second-monitor and scale-factor checks belong to the verification step.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Depends on: [Build the bridge, models, window shell and control API of the GPUI app](01M7G98TSH0NECTN18XVY7M1X3-build-the-bridge-models-window-shell-and-control-api-of-the-gpui-app.md)
- Depends on: [Build the GPUI component library](01M7G99SFTNMSNGGE26ZNF7AA4-build-the-gpui-component-library.md)
