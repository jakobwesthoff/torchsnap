---
title: "Register the global shortcut on Wayland through the GlobalShortcuts portal"
kind: feature
component: platform
status: needs-discussion
impact: high
---

# Register the global shortcut on Wayland through the GlobalShortcuts portal

On a Wayland session the in-app
global shortcut never fires from normal focus. The fix is to register the
shortcut through the XDG `GlobalShortcuts` portal on Wayland, and keep the
X11 path for pure X11 sessions.

GNOME implements the portal from GNOME 48
(<https://release.gnome.org/48/developers/>); the first Plasma version
with it is not checked.

## Problem

The `Hotkeys` trait of `crates/torchsnap-platform` has no Linux
implementation yet (`unsupported/hotkeys.rs`). The natural one is the
`global-hotkey` crate the platform crate already depends on, whose Linux
backend is X11-only. It installs an `x11rb`/`XGrabKey` grab against
XWayland's X server. Mutter does not forward key events to XWayland
grabbers when a Wayland-native window holds focus, so the grab is
effectively unreachable for most users.

Verified upstream: `~/.cargo/registry/src/index.crates.io-*/global-hotkey-0.11.0/src/platform_impl/`
routes Linux to `x11/mod.rs` (x11rb `grab_key`). No Wayland or portal
backend exists.

Until this lands, the global shortcut is a keyboard shortcut the user
defines in the desktop that runs the executable; a second start toggles
the launcher (ADR 154). For a gadget's shortcut it runs
`torchsnap --trigger <gadget id>/<shortcut id>` (ADR 167). The gadget's page
in Settings shows that command in place of the recorder. The shortcuts the
portal registers replace these commands.

## Decision

Implement the `org.freedesktop.portal.GlobalShortcuts` integration locally
and do not wait for upstream. Ship it as a Linux implementation of the
`Hotkeys` trait in `crates/torchsnap-platform`, in its `linux/` directory.

- **Wayland sessions** (`$WAYLAND_DISPLAY` set): register via the portal
  through `ashpd`.
- **Pure X11 sessions** (e.g. `GDK_BACKEND=x11`, Xfce spins): keep using
  `global-hotkey`, so the X11 path keeps working.
- **macOS and Windows**: unchanged.

## Implementation sketch

### Dependency

```toml
# crates/torchsnap-platform/Cargo.toml
[target.'cfg(target_os = "linux")'.dependencies]
ashpd = { version = "0.13", default-features = false, features = ["async-io", "settings", "global_shortcuts"] }
```

`ashpd` exposes the portal under `ashpd::desktop::global_shortcuts`
with a safe async API over `zbus`. The crate already depends on `ashpd`
0.13 with `async-io` and `settings` (`linux/icon_theme.rs` reads the
icon theme through it), so only the `global_shortcuts` feature is new,
and the licence check covers what that feature pulls in (AGENTS.md,
"Dependencies"). `Hotkeys` is a main-thread trait while `ashpd` is async,
so the module has to bridge the two.

### Platform module

A `hotkeys` module in `crates/torchsnap-platform/src/linux/`, chosen in
`linux::build` (`linux/mod.rs`) by the session as the overlay is:

- `Hotkeys::replace` binds the shortcuts with `(id, description,
  preferred_trigger)` tuples. The launcher's combo becomes one of them, and
  gadget-declared shortcuts are added with their gadget id as the
  portal-side id. The returned map of refused keys carries what the
  compositor refused.
- An activation stream goes out through `PlatformSinks::on_hotkey`, so the
  launcher-toggle versus gadget routing in `crates/torchsnap-gadget-host/src/shortcuts.rs`
  (`register_all_shortcuts` and the press handling) stays as it is.
- A `receive_shortcuts_changed()` stream writes the new combos back into
  the settings store, so the settings window reflects reality.
- Hold the portal Session object for the lifetime of the app. If it drops,
  the bindings disappear.

Runtime detection: `std::env::var("WAYLAND_DISPLAY").is_ok()`.

## Decisions

- 2026-12-10: Wayland first. X11 sessions keep the `global-hotkey` path, tried with XFCE.
- 2026-12-10: not part of the first Linux release, which is out since 0.18.0-beta.2 (the beta counts, decided 2026-12-26). It uses the desktop's keyboard shortcut running the executable, and its settings explain the setup in place of the recorder. Linux's `Platform` has `Features::global_shortcut` false, which hides the recorders in Settings and the welcome and keeps `GpuiHostServices::register_shortcuts` from registering anything; this todo sets it true where the portal registers.

## Ideas and questions to discuss

Collected on 2026-12-30. None of them is decided or tried. The portal stays
the first choice; the question is what to do where it is missing. Adopting
one of these ideas changes the second non-goal below.

- **Bind through the compositor.** Sway and Hyprland accept key bindings at
  runtime over their IPC sockets. Torchsnap could register a binding that
  runs its executable, as the user does by hand today. Is that worth code
  per compositor, or are instructions in the settings enough?
- **KDE Plasma without the portal.** KDE's own shortcut service,
  `org.kde.kglobalaccel` on the session bus, registers a key and reports
  presses as a signal, without starting a process. Is it needed for any
  Plasma version we want to support?
- **GNOME before 48.** The app could write a custom shortcut through
  `gsettings`. That edits the user's settings and leaves the entry behind
  after a crash. Would it be acceptable as an offer the user confirms, or
  not at all?
- **Conflicts.** A binding made this way can collide with one of the
  desktop or the user. Should Torchsnap look for an existing binding first,
  leave it alone and say that the shortcut is taken? How reliable is that
  check on each desktop?
- **Lifetime.** Runtime bindings can disappear when the compositor reloads
  its configuration, and can stay after a crash. Who binds again, and who
  cleans up on quit, at the next start and on uninstall?
- **Which methods to offer.** Should the settings say which method is
  active, and show the command to bind by hand where none works?

## App identity

The portal identifies an app by its sandbox. An app without one calls
`org.freedesktop.host.portal.Registry.Register(app_id, options)` once,
before any other portal call, and the app id must match the basename of
an installed `.desktop` file
(<https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.host.portal.Registry.html>).
So the shortcut needs the packaged `.desktop` file, which exists as
`packaging/linux/app.torchsnap.desktop` (ADR 160). How GNOME's and KDE's
portal backends behave without the registration is not checked.

## Key capture

The recorder of the X11 path needs a key capture with names for Linux key
codes: `KeyCapture::key_name` returns `None` in
`crates/torchsnap-platform/src/unsupported/key_capture.rs`, and
`PlatformKeySource` in `crates/torchsnap-app/src/services/key_source.rs` asks
it for the physical key. The table belongs next to the capture in
`torchsnap-platform`, and the stub goes with it. On Wayland the portal owns
the binding, so the recorder and its capture are not needed there.

## Settings UI impact

The shortcut recorder of the General settings page
(`crates/torchsnap-ui/src/controls/shortcut_recorder.rs`) becomes meaningless
on Wayland. The portal owns the mapping, and any change the user makes in the
app would be overwritten or silently ignored by the compositor. Hide it.

Concretely:

- **Detect the portal path**: the platform crate reports whether shortcuts
  are portal-managed on this session, and the settings page reads it.
- **Wayland branch of the settings page**: replace the recorder with a short
  note:

  > *Torchsnap's global shortcut is managed by your desktop environment.
  > Open GNOME Settings → Keyboard → Keyboard Shortcuts to view or change it.*
  > *[Open Keyboard Settings]* (button invoking `gnome-control-center keyboard`
  > or `gio launch /usr/share/applications/gnome-control-center.desktop keyboard`).

- On non-Wayland Linux the recorder stays, since it still works via the X11
  grab path.
- The wording stays compositor-neutral ("your desktop environment") because
  KDE Plasma and wlroots-based compositors also expose the portal-bound
  shortcuts in their own keyboard settings pane.

### Where the user actually goes

- GNOME 45+: Settings → Keyboard → *View and Customize Shortcuts*. A grouped
  section *Global Shortcuts* lists each app that called `bind_shortcuts` by
  its portal id.
- KDE Plasma: System Settings → Shortcuts, listed per app.
- Other Wayland compositors whose portal backend implements
  `GlobalShortcuts`: their respective keyboard config UIs, if any.
  `xdg-desktop-portal-wlr` does not implement it (see *labwc*).

## labwc

On Raspberry Pi OS (Debian 13) with labwc 0.20.2 and
`xdg-desktop-portal-wlr` 0.7.1 as the preferred portal backend, the
portal exposes no `org.freedesktop.portal.GlobalShortcuts` interface
(`busctl --user introspect org.freedesktop.portal.Desktop
/org/freedesktop/portal/desktop`, 2026-10-23). The portal path does not
cover labwc. There the shortcut has to come from a `<keybind>` in
`~/.config/labwc/rc.xml` that runs the executable, as on GNOME in the first Linux release. Not checked: other wlroots compositors
with a portal backend of their own.

## UX notes worth internalising before coding

- **First-run consent dialog.** The compositor shows a modal on the first
  `bind_shortcuts`, listing every shortcut the app wants with the suggested
  combos. The user can accept, customise or reject. Surface this in onboarding
  copy so it does not read as a security warning.
- **The app proposes, the user disposes.** `preferred_trigger` is a
  suggestion; the compositor-negotiated combo is the real one. Always read
  back the result of `bind_shortcuts` rather than assuming the preferred
  trigger was honoured.
- **`configure_shortcuts`** exists and lets the app request a new trigger, but
  it typically prompts the user again. Use it sparingly, for example if the
  user renames the shortcut in the gadget list.
- **Session lifecycle.** Dropping the session makes the bindings vanish. Tie
  its lifetime to the app's main `run_loop`.

## Non-goals

- Replacing `global-hotkey`. Keep it for Windows, macOS and X11-session Linux.
- Supporting compositors without a `GlobalShortcuts` portal backend, such
  as labwc and other compositors on `xdg-desktop-portal-wlr`. They fall
  through to the X11 path and live with a keybinding that runs the executable.

## Pointers

- `crates/torchsnap-platform/src/lib.rs`, trait `Hotkeys` and
  `crates/torchsnap-platform/src/unsupported/hotkeys.rs`: the seam for the
  Linux implementation.
- `crates/torchsnap-gadget-host/src/shortcuts.rs`, `register_all_shortcuts`: shortcut
  registration fan-out.
- ashpd docs: <https://docs.rs/ashpd/0.13.10/ashpd/desktop/global_shortcuts/>
- Portal spec: <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html>

## Relations

- Relates to: [Check the launcher in Alt-Tab on GNOME](01KMH12N6QN7N3MTE2ABQP9ZQ9-check-the-launcher-in-alt-tab-on-gnome.md), the shortcut path of the first Linux release
