# 4. Keep the app Accessory by default and offer Show in Dock

Date: 2026-03-24

## Status

Accepted

Amended by [68. Choose each Linux service's implementation from what the desktop session offers, once at start](0068-choose-each-linux-service-s-implementation-from-what-the-desktop-session-offers-once-at-start.md): the app's activation and Dock policy are calls of the trait `AppActivation`, one of the four traits that replace `NativeWindow`.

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

The Tauri build set Accessory in `setup()`, after the process had started as
a Regular app, so yabai attached to it and managed its windows.

## Decision

A launcher app is invisible in the Dock and the app switcher and reachable
through its global shortcut and a menu bar icon. By default the app stays
Accessory: no Dock icon and no Cmd+Tab entry. The global shortcut is the
setting `global_shortcut`, which defaults to `CmdOrCtrl+Shift+Space`. The
tray icon (`tray.rs`) is a template image that the menu bar tints. A left
click on it toggles the launcher, and its menu has the entries Open
Launcher, Check for Updates, Settings, Developer Tools (only while the
developer console is on) and Quit Torchsnap.

During startup the app shows itself as a Regular app for a moment and then
returns to Accessory, so window managers that observe only Regular apps
attach to it. `AppActivation::set_regular_activation` switches the policy,
and the platform step of the start order turns Regular on and, 100 ms
later, ends the phase in the state `dock::shown` holds.

The `show_in_dock` setting (off by default, "Show in Dock" on the General
page) makes the app a Regular app. It applies at once, in this order:
the policy, then the menu bar, then the activation. With it on at start,
`dock::init` keeps the app Regular after the phase. With it off at start,
`dock::init` makes no call, so the 100 ms phase is not cut short.

A Regular app has a menu bar and a Dock menu, both set by `dock.rs`
(Torchsnap, Launcher, Edit and Window menus; Open Launcher, Settings and,
while the developer console is on, Developer Tools in the Dock menu). An
Accessory app has no menu bar. A click on the Dock icon shows the
launcher; AppKit reports that click only while no Torchsnap window is
visible.

An app that is active when it becomes Regular may get no menu bar from
a plain activation. It gives up its active state (`deactivate_app`) and
takes it again one timer tick later. This happens when the user turns the
switch on in the window and when the app starts Regular while active. A
change that arrives from a reload of `settings.json` activates nothing.

The launcher is a panel that is ordered front without activating the app.
A hidden app shows no windows, so `OverlayWindow::show` unhides the app
without activating it before it orders the panel front.

## Consequences

- yabai and window managers that behave like it manage the Settings,
  welcome, update and developer console windows like the windows of any
  other app.
- The Dock icon may show for a moment at launch.
- The switch back needs a gap. With the plain AppKit probe, 0 ms and 1 ms
  left the window without an AX reference (1 ms in two of three runs),
  and 10 ms, 50 ms and 100 ms worked in three runs each. The app keeps
  100 ms.
- Cmd+H and Opt+Cmd+H are bound in every window. While the app is
  Accessory their handlers do nothing, because the menu bar that shows
  them does not exist.
- With the switch on, the Dock click does not show the launcher while a
  Torchsnap window is visible.
