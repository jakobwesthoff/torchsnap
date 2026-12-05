---
title: "Build the welcome window in GPUI"
kind: feature
component: frontend
status: blocked
origin: discussion
tags: [gpui-rewrite, ux]
---
# Build the welcome window in GPUI

The first-run welcome window (four pages) is rebuilt in GPUI with the welcome state moved into core. Round 2c: the preview uses real launcher components if that is cheap (about two hours of work), otherwise only the mascot ships and the existing todo for the animated preview stays open. LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; PKG, ARCH, REL, DOCS are the plan files named in the plan todo; `LOG/plans/rewrite-research-windows.md` section 1.3 is the behaviour specification.

## Scope

- F10c welcome state in core (copy of `src-tauri/src/welcome.rs`): revision 1, `welcome.seenRevision` with a malformed value counting as unseen, ready and finish state, the finishing flag, the 60 s first-check delay, the hook that turns the launcher shortcut into "finish" while ready. Tests for each transition, the malformed revision, quit before finishing storing nothing, the shortcut hook.
- WW window: four pages with back and forward, dots, a 280 ms fade honouring Reduce Motion, page 3's switches (launch at login, automatic checks) with the privacy sentence kept, page 4 with the shortcut keys and the "Open the launcher" link, the close veto until page 4 with the disabled close button and a Cmd+W test, `WelcomeModel` over F10c, the launcher-shortcut hook through `HostServices`, Show Welcome from Settings reopens it. The preview uses `shared/launcher_parts/` as a still picture if cheap, otherwise only the mascot.
- Doc notes: `welcome-window`, `welcome-steps`.

## Done when

ARCH 9.1; the 18 behaviours of `WelcomeWindow.test.tsx` that are not DOM details; welcome tests (revision compare, malformed means never seen, finish by shortcut, first check at 60 s, nothing stored on quit, close refused before page 4). App run: first run on a temporary profile through the profile override, the launcher shortcut finishes the welcome.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Depends on: [Build the Settings window shell, General page and shortcut section](01M7G9BFJKGHD93NKP5R083CDV-build-the-settings-window-shell-general-page-and-shortcut-section.md)
- Relates to: [Animate the launcher preview in the welcome window](01M3A6B1D9W8A0TEC6Y4QD9S1A-animate-the-launcher-preview-in-the-welcome-window.md), stays open if only the mascot ships
