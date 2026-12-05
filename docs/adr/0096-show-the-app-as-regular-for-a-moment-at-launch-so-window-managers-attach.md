# 96. Show the app as Regular for a moment at launch so window managers attach

Date: 2026-11-16

## Status

Accepted

Amends [7. Use Accessory activation policy with tray icon](0007-use-accessory-activation-policy-with-tray-icon.md)

## Context

The GPUI build starts as an Accessory app: `WindowingRequest::Headless`
sets the policy before the run loop, and the bundle's `Info.plist` sets
`LSUIElement`. The yabai tiling manager (v7.1.25) listed the windows of
such a process with `has-ax-reference: false`, an empty role and
subrole, `can-resize: false` and `is-visible: false`, so it never
managed them. The Accessibility API itself reports the same windows as
`AXWindow` with subrole `AXStandardWindow` and lists them in the app's
`AXWindows`.

A plain AppKit app with one titled, resizable window, without GPUI,
shows the same split. Launched as Accessory its window has no AX
reference in yabai. Launched as Regular it has one. An app that starts
Accessory and is switched to Regular and back to Accessory, 0.1 s to 2 s
after launch and before the window opens, keeps the AX reference.

The Tauri build set Accessory in `setup()` (ADR 0007), after the process
had started as a Regular app, so yabai attached to it and managed its
windows.

## Decision

The app stays Accessory: no Dock icon and no Cmd+Tab entry. During
startup it shows itself as a Regular app for a moment and then returns
to Accessory, so window managers that observe only Regular apps attach to
it. `NativeWindow::set_regular_activation` switches the policy, and the
platform step of the start order turns Regular on and, 100 ms later,
Accessory off again.

## Consequences

- yabai and window managers that behave like it manage the Settings,
  welcome, update and developer console windows like the windows of any
  other app.
- The Dock icon may show for a moment at launch.
- The switch back needs a gap. With the plain AppKit probe, 0 ms and 1 ms
  left the window without an AX reference (1 ms in two of three runs),
  and 10 ms, 50 ms and 100 ms worked in three runs each. The app keeps
  100 ms.
