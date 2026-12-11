# 87. Run gadget programs on Linux with a per-system command profile

Date: 2026-12-11

## Status

Accepted

Amends [21. Run commands only as the manifest rules grant, bind them to what the install review shows and resolve the program at each call](0021-run-commands-only-as-the-manifest-rules-grant-bind-them-to-what-the-install-review-shows-and-resolve-the-program-at-each-call.md)

Amends [82. Keep command rules out of all of Torchsnap's own directories](0082-keep-command-rules-out-of-all-of-torchsnap-s-own-directories.md)

## Context

ADR 21 built the confinement of a gadget's `command` capability on macOS values. Three of them are per system: the directory below which each call's `cwd/`, `home/` and `tmp/` are created (the temporary directory, which is the shared `/tmp` on Linux), the fixed `PATH` (`/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin`) and the host environment keys that pass to the program (the locale keys and `__CF_USER_TEXT_ENCODING`). The child's environment is cleared, so on Linux it lacked the variables that reach the desktop session.

The opener list of the manifest crate named `open`, `xdg-open` and `start`, and its list of rejected environment keys named the loader, interpreter and git hooks but not the variables with which GTK, GIO, Qt, GStreamer, glibc and OpenSSL load modules.

## Decision

**The `command` capability runs on Linux, with its per-system values in one `CommandProfile`.** The profile holds the child's `PATH` (`search_path`), the directory for the per-call directories (`spawn_base`) and the host environment keys that pass to the program besides `LC_*` (`inherited_keys`). The app builds it once at start and hands it to every `CommandCap` through `ProvisioningContext`. The capability has no per-system branches.

| | macOS | Linux |
| --- | --- | --- |
| `spawn_base` | the temporary directory | the run directory of ADR 79 |
| `inherited_keys` | `LANG`, `LANGUAGE`, `TZ`, `__CF_USER_TEXT_ENCODING` | `LANG`, `LANGUAGE`, `TZ`, `DISPLAY`, `WAYLAND_DISPLAY`, `XAUTHORITY`, `DBUS_SESSION_BUS_ADDRESS`, `XDG_RUNTIME_DIR` |
| `search_path` | `/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin` | `/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/snap/bin:/var/lib/flatpak/exports/bin:/home/linuxbrew/.linuxbrew/bin:~/.local/bin:~/.local/share/flatpak/exports/bin` |

The macOS values are those ADR 21 describes. On Linux `~` in the search path is the user's home directory, expanded when the profile is built, and the user-owned directories come last.

**Shared lists in the manifest crate, the same on both systems.**

- The openers `kde-open`, `kde-open5`, `gnome-open`, `exo-open`, `gtk-launch`, `mimeopen` and `handlr` join `open`, `xdg-open` and `start`. A multi-purpose program such as `gio` or `gdbus` stays allowed, as `osascript` is on macOS.
- A rule cannot declare the environment keys that make a program load code: `GTK_MODULES`, `GTK3_MODULES`, `GTK_PATH`, `GIO_EXTRA_MODULES`, `GIO_MODULE_DIR`, `QT_PLUGIN_PATH`, `QT_QPA_PLATFORM_PLUGIN_PATH`, `GST_PLUGIN_PATH`, `GST_PLUGIN_SYSTEM_PATH`, `GCONV_PATH`, `OPENSSL_CONF`, `OPENSSL_ENGINES` and `OPENSSL_MODULES`, next to `LD_*` and `DYLD_*`.
- A rule cannot declare the session keys of the Linux profile either, so no rule can set them.

**A `path-under` argument reaches the program as its canonical path**, as a `path-under` environment value and the working directory already do. The path that was checked is the path the program reads, so a link such as `/proc/self/cwd` cannot lead somewhere else in the child.

**The folder with `settings.json` is an own directory where it is a folder of its own.** ADR 82 says `settings.json` lies in the app data directory, which holds on macOS. On Linux it lies in `~/.config/app.torchsnap`. `AppDirs::own_dirs` lists that folder as `OwnDir::Config` when it differs from the app data directory, so a command rule cannot reach it, at load, in the install review and at each call, as it cannot reach the data, cache and log folders. A refusal names it "Torchsnap's settings folder". On macOS the list is unchanged.

**No operating system sandbox**, on either system.

## Consequences

- On macOS a rule that declares one of the added keys or names one of the added openers is refused, in the install review and at load.
- The opener check compares the name of the resolved file. On macOS the system kills a verbatim copy of `/usr/bin/open` at its start; on Linux nothing in the host stops a copy of an opener under another name.
- The containment checks compare path components ignoring case. On a case-sensitive file system they can report a path as inside an own directory that is not, which errs toward denying.
