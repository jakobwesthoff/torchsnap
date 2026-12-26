---
title: "Build a keybind system with user rebinding and gadget shortcuts"
kind: feature
component: ui
---
# Build a keybind system with user rebinding and gadget shortcuts

Extend the in-app key bindings into a general-purpose keybind system that supports user configuration and gadget-defined shortcuts.

## What exists

- One in-app binding table: `crates/torchsnap-app/src/keymap.rs` installs every binding (`all_bindings`). The fixed keys are `KeyTable`s with one column per system: `app_keys()`, `text_field_keys()` and one `keys()` per window (ADR 0034). Only the launcher and the console add bindings made at run time. A key the UI shows is drawn from the same constants.
- The shortcut recorder (`crates/torchsnap-ui/src/controls/shortcut_recorder.rs`) and the shortcut sections of the settings pages: the global launcher shortcut on General, and the shortcut items a gadget declares on its own page (`crates/torchsnap-app/src/windows/settings/pages/gadget.rs`).
- Global OS shortcuts in `crates/torchsnap-gadget-services/src/host_api/shortcuts.rs` and `crates/torchsnap-app/src/shortcuts.rs`, registered through the `Hotkeys` trait of `crates/torchsnap-platform`.

What remains is user overrides for the in-app keys, the conflict rules for gadget shortcuts and a gadget API for in-app keys.

## Requirements

- **Built-in shortcuts**: ESC to dismiss, arrow keys to navigate,
  Enter to execute, Tab for completion, etc.
- **User-configurable**: Users can rebind any shortcut via settings
- **Gadget-extensible**: Gadgets must be able to register their own
  keybindings (e.g. clipboard manager binding Cmd+Shift+V to show
  clipboard history, or a gadget adding Cmd+K for its action palette)
- **Conflict resolution**: What happens when two gadgets claim the
  same keybind? Priority system? User override? Error?
- **Context-aware**: Some keybinds only apply in certain states
  (e.g. within the launcher vs within settings, or when a specific
  gadget result is selected). GPUI key contexts already separate the
  windows.
- **Discoverability**: Show available keybinds somewhere (footer
  hints, settings page, cheat sheet command)

## Design questions

- Where do user overrides live, and how do they reach `keymap.rs`, which
  installs its bindings once at start from the constant tables?
- Are keybinds stored in the settings store alongside other
  settings, or a separate config file?
- How do gadgets declare their default keybinds in their manifest?
- Should modifier keys on result rows be part of this system or the
  action model? ADR 0006 fixes them per action slot (`primary` Enter,
  `secondary` Cmd+Enter, `copy` Cmd+C, `reveal` Cmd+Shift+R, `delete`
  Cmd+Backspace, `open-settings` Cmd+,), in one table of the launcher
  window (`keys()` in `crates/torchsnap-app/src/windows/launcher/actions.rs`,
  one `slot_*` key context per slot, with the keys in
  `crates/torchsnap-app/src/shared/launcher_parts/slots.rs`). User
  rebinding would change that table.

## Gadget-defined actions with their own bindings

ADR 0006 defers these. In gadget views, actions run by the slot keys
only. If a view's actions get shortcuts one day, they come from an
allowlist: Cmd, Ctrl or Alt held, not a host key, at most 16 per
surface (ADR 0005, "No per-action shortcut"). Neither is built; the todo
"Check shortcuts on gadget actions against the allowlist once actions can
carry one" holds the rule. A rule for user rebinding of those keys should
match it. Points raised so far for result rows, none
decided:

- They would sit next to the fixed slots of a row, which since the new
  gadget interface are `Actions` with one optional field per `Slot`
  (`gadgets/ui-kit/src/actions.rs`), for example as a `custom` list
  whose items carry a label, a command and a requested binding.
- A requested binding can collide with the slot keys, with launcher
  keys (Esc, arrows, Tab, Cmd+K) and with other custom actions. ADR 0006
  makes the host responsible for shortcut assignment, so a gadget can
  only request a binding.
- User rebinding needs a stable name per custom action, for example
  `zerotier.show-members`. Slots are named by their field and do not
  need one. The name is for bindings only. The command still decides
  what runs.
- A settings page that lists rebindable actions must know them without
  running a search, which points to declaring them in the gadget
  manifest and referencing them by name from entries.
- An action without a binding is reachable only through an action
  palette, which does not exist yet.

## Implementation sketch

1. A registry that maps action IDs to key combos, fed by the table of `keymap.rs` and by gadget declarations.
2. Store user overrides in the settings store and apply them when the bindings are installed.
3. A settings page showing all registered keybinds with rebind capability, using the shortcut recorder.
4. Gadget API: a way to declare `{ id, default combo, description }` in the manifest, next to the shortcut items gadgets declare today.
