---
title: "Bind the keys from one table per crate with a key for each system"
kind: refactor
component: ui
origin: discussion
tags: [linux]
---
# Bind the keys from one table per crate with a key for each system

The key bindings of the app and its components are written with `cmd-`, such as `cmd-k` and `cmd-f` in the console and `cmd-c`, `cmd-a` and `cmd-left` in the text fields. GPUI reads `cmd` as the platform modifier, which is the Super key on Linux (`gpui-0.3.0/src/platform/keystroke.rs`, around line 170), so on Linux the shortcuts would need Super, which GNOME keeps for itself, instead of Ctrl. Read in the code on 2026-12-10, not tried. The console's key hints in the GNOME VM show the Mac glyph for Cmd. The keys that differ go beyond Cmd and Ctrl: macOS moves and deletes by word with Option (`alt-left`, `alt-backspace`), GTK with Ctrl, and Alt+Left there means "back"; the text field's Emacs keys (`ctrl-a`, `ctrl-e`, `ctrl-w`) clash with Ctrl+A and Ctrl+W on Linux.

## Design

Each crate gets a key table: one row per key, with the keys for each system, the action and the context. The actions and their handlers stay where they are (`actions!`, `on_action`); the table only says which key dispatches which action on which system.

```rust
#[rustfmt::skip]
pub fn keys() -> KeyTable {
    KeyTable::new()
        //    Keys                                       Action            Context
        .bind(all("enter"),                              Submit,           field)
        .bind(mac("cmd-c").linux("ctrl-c"),              Copy,             with_selection)
        .bind(mac("alt-left").linux("ctrl-left"),        WordLeft,         field)
        .bind(all("home"),                               Home,             field)
        .bind(mac("cmd-left"),                           Home,             field)
        .bind(mac("ctrl-a"),                             Home,             field)
}
```

- `Keys` holds an optional key per system. `all(k)` sets every system; the free functions `mac(k)` and `linux(k)` start a chain that sets one system, and the methods `.mac(k)` and `.linux(k)` add the next, in any order. `mac(k)` alone means macOS only, `linux(k)` alone Linux only. All are `const fn`; setting one system twice (`all("enter").linux(..)`, `mac(..).mac(..)`) panics. Windows would be one more field and method.
- `KeyTable::bind<A: Action + Clone>(keys, action, context: Option<&str>)` stores the row; `bindings(os)` builds the `KeyBinding`s for one system and skips rows without a key there; `key_of::<A>(os)` gives the key a label shows (tray, launcher footer); `narrow::<A>(context)` lets the app narrow a component's row to a window's context (today `keymap.rs` finds Cmd+Backspace and Ctrl+U by their key string to do this).
- One table per crate: the text field's keys belong to `torchsnap-ui`, which does not know the app. Each module's `keys()` replaces its `bindings()`; `crates/torchsnap-app/src/keymap.rs` collects the tables and installs them for `host_os()` once at start, as it installs every window's bindings today. Contexts stay constants in their modules; the table names the constant, not a string literal.
- Rows aligned in columns need `#[rustfmt::skip]` on the function.
- The app keys: Quit, CloseWindow and OpenSettings take `mac("cmd-…").linux("ctrl-…")`; Minimize, HideApp and HideOthers are macOS only. The Emacs keys of the text field are macOS only.
- The global shortcut is a separate matter (GlobalShortcuts portal todo).

## Decisions

- 2026-12-10, Jakob: the Emacs keys of the text field stay macOS only.
- 2026-12-10, Jakob, after a code sketch: one key table per crate instead of `secondary-` and per-module lists, with the chain `mac(..).linux(..)` (not a `per(mac, linux)` function) and `linux(..)` for Linux-only keys. The table comes before the Linux keys, so they are written once.

## Done when

- Tests build every table for both systems on any host: every key parses, no key is bound twice in one context on one system, and the keys a label shows exist on every system.
- On the GNOME VM, Ctrl+C, Ctrl+V, Ctrl+A and Ctrl+F work in the console and the settings, word keys use Ctrl, and the hints say Ctrl.
- macOS behaves as before; its visual references do not change.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
- Relates to: [Build a keybind system with user rebinding and gadget shortcuts](01KMH12N6R0MQ94RWAV32ECZDN-build-a-keybind-system-with-user-rebinding-and-gadget-shortcuts.md)
