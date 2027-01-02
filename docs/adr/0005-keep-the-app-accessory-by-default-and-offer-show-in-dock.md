# 5. Keep the app Accessory by default and offer Show in Dock

Date: 2026-03-24

## Status

Accepted

## Context

The user opens Torchsnap with its global shortcut or through the icon in the
menu bar. An entry in the Dock or in the app switcher is not needed for
that.

macOS gives every app an activation policy. A Regular app has an icon in
the Dock, an entry in the app switcher (Cmd+Tab) and a menu bar. An
Accessory app has none of them, but can show windows all the same. Linux
has no such policy, so this decision is about macOS only.

Window managers such as yabai, which arrange the windows of other apps,
have trouble with an Accessory app. In tests with yabai 7.1.25, it did not
manage the windows of an app that started as Accessory, and it did manage
those of an app that started as Regular. This had nothing to do with GPUI,
the UI framework, as a small test app without it behaved the same. But an
app that had been Regular for a moment after its start, before its first
window opened, stayed managed after the switch back to Accessory.

## Decision

Torchsnap is an Accessory app by default. The switch **Show in Dock** on the
General page of the settings makes it a Regular app. It is off by default
and works at once, without a restart.

**At the start, the app is Regular for 100 ms.** It starts as Accessory,
switches to Regular and then back, so that window managers notice it. With
Show in Dock on, it stays Regular. The time in between is needed: in the
tests, a switch back after 0 or 1 ms mostly went unnoticed, and 10, 50 and
100 ms worked every time.

**A Regular app has the menus of one.** While Show in Dock is on, the app
has a menu bar and a menu on its Dock icon. A click on the icon shows the
launcher.

**Turning the switch on activates the app anew.** An app that is active
while it becomes Regular may not get its menu bar. So Torchsnap gives up
being the active app and takes that state back a moment later. It does so
only when the user turns the switch in the settings window, or when it is
already active at a start with the switch on. A change that someone writes
into `settings.json` must not pull the user away from another app.

**The launcher leaves the other app active.** In both modes it gets the
keyboard without activating Torchsnap. macOS shows no window of an app that
the user has hidden, so Torchsnap is unhidden first, which does not activate
it either.

## Consequences

- yabai, and window managers that work like it, arrange the settings and the
  other auxiliary windows like those of any other app.
- The Dock icon may show for a moment at the start.
- macOS reports a click on the Dock icon only while no window of Torchsnap
  is visible. With the settings open, for example, the click does not show
  the launcher.
- The shortcuts Cmd+H and Opt+Cmd+H, which hide apps, are bound in both
  modes. They do nothing while the app is Accessory, as the menu bar that
  shows them is missing then.
