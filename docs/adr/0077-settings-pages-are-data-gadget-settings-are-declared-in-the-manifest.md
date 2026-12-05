# 77. Settings pages are data; gadget settings are declared in the manifest

Date: 2026-11-15

## Status

Accepted

## Context

A gadget's settings UI is a React component today. The manifest names
a `settings-bundle` and a `[frontend.settings]` component, which the
settings window mounts. The calculator and bangs gadgets ship such
bundles, and the native clipboard manager has a hand-written React
page. These pages talk to their gadget through the messaging channel
(`handle-message`), with method names such as `stats`,
`clear_history` and `refresh`.

The GPUI settings window mounts no gadget code. Every settings page,
the host's own pages included, is drawn by one renderer from a
description.

## Decision

### The model

`torchsnap_core::settings::page` defines the description:
`SettingsPage` holds `Section`s, a `Section` an optional title and
`Item`s. An `Item` is one of nine types: `toggle`, `slider`, `number`,
`text`, `choice`, `shortcut`, `stats`, `action` and `note`. Host pages
and gadget pages use the same model and the same validation.

A native gadget returns its page from `Gadget::settings_page()`. A
WASM gadget declares it in its manifest, and its bridge returns the
parsed page from the same method. A gadget without a page returns
`None` and gets the generic header with the enable switch.

### Manifest syntax

`[settings]` stays the only place that declares keys and their
defaults. `[settings-page]` describes the page and refers to those
keys:

```toml
[settings]
historyEnabled = true
retentionDays = 30

[shortcuts]
open-history = { label = "Open History", default = "CmdOrCtrl+Shift+H" }

[[settings-page.section]]
title = "History"

  [[settings-page.section.item]]
  type = "toggle"
  key = "historyEnabled"
  label = "Keep a history"

  [[settings-page.section.item]]
  type = "slider"
  key = "retentionDays"
  label = "Keep entries for"
  min = 1
  max = 365
  format = { unit = "day", plural = "days", labels = { "365" = "1 year" } }
  enabled-when = { key = "historyEnabled", is = true }

  [[settings-page.section.item]]
  type = "shortcut"
  shortcut = "open-history"

  [[settings-page.section.item]]
  type = "stats"
  message = "settings_stats"
  refresh = true

  [[settings-page.section.item]]
  type = "action"
  label = "Clear history"
  message = "settings_clear_history"
  button = "Clear"
  style = "destructive"
  confirm = "Clear the whole history?"
```

`[settings-page]` holds only `section`, an array of at least one
table. A section holds an optional `title` and `item`, an array of at
least one table. Every item has a `type` and exactly the fields of its
type:

| `type` | Required fields | Optional fields | Stored value |
|---|---|---|---|
| `toggle` | `key`, `label` | `description`, `enabled-when` | boolean |
| `slider` | `key`, `label`, `min`, `max` | `step` (default 1), `format`, `description`, `enabled-when` | number |
| `number` | `key`, `label` | `min`, `max`, `description`, `enabled-when` | number |
| `text` | `key`, `label` | `placeholder`, `secret` (default false), `description`, `enabled-when` | string |
| `choice` | `key`, `label`, `options` | `description`, `enabled-when` | the chosen option's `value` |
| `shortcut` | `shortcut` | `label`, `description` | accelerator string |
| `stats` | `message` | `label`, `refresh` (default false) | none |
| `action` | `label`, `message` | `description`, `button` (default `"Run"`), `style` (`"normal"` or `"destructive"`, default `"normal"`), `confirm`, `enabled-when` | none |
| `note` | `text` | `link = { label, url }` | none |

- `options` is an array of `{ value, label }` tables with string
  values.
- `format` is a table with the optional fields `unit`, `plural` and
  `labels`. A slider value shows as the text in `labels` whose key is
  that number. Otherwise it shows as the number followed by `unit`, or
  by `plural` when the value is not 1 and `plural` is set.
- A slider or number item whose `[settings]` default is a TOML
  integer stores whole numbers as JSON integers, and its `min`, `max`
  and `step` must be whole numbers. With a float default it stores
  JSON floats. A gadget that reads such a key as an integer type, as
  the calculator reads `retentionDays` as `u32`, keeps working.
- A `shortcut` item names an id of `[shortcuts]`. Its value lives
  under `gadgets.<gadget id>.shortcut.<shortcut id>`, the key the host
  registers shortcuts from, and its label defaults to the label in
  `[shortcuts]`. It needs no `[settings]` entry, since its default is
  the one in `[shortcuts]`.
- `enabled-when` is one condition table or an array of them. A
  condition is `{ key, is = <value> }` or `{ key, is-not = <value> }`.
  The item is enabled when every condition holds against the current
  values; numbers compare by value, so `1` equals `1.0`.
- In the model the `message` of a stats item is its `source` and the
  `message` of an action item is its `action`, since host pages name
  core calls there.

### Validation at manifest load

A manifest whose `[settings-page]` breaks one of these rules is
rejected, and the message names the section, the item and its type:

- an item whose `type` is missing or unknown, a required field that
  is missing, and a field that its type does not have;
- a `key` that `[settings]` does not declare, a `shortcut` that
  `[shortcuts]` does not declare, and a key or shortcut used by two
  items;
- a default whose type does not fit the item: boolean for `toggle`,
  number for `slider` and `number`, string for `text` and `choice`;
- a slider with `min >= max`, `step <= 0` or a default outside
  `min..=max`; a number item with `min > max` or a default outside its
  bounds; bounds or a step that are not whole numbers while the
  default is an integer; a `format.labels` key that is not a number
  inside the slider's range;
- a choice with fewer than two options, two options with the same
  value, or a default that is not one of the values;
- a condition on a key that `[settings]` does not declare, with both
  or neither of `is` and `is-not`, with a value that is not a
  boolean, number or string, or with a value whose type differs from
  the key's default; an empty `enabled-when` array;
- a string field that is set but empty or only whitespace, which
  covers every label, description, title, text, placeholder, button
  caption, confirm question, message, option value, unit and format
  label; a `message` that does not start with `settings_` followed by at
  least one more character; a link whose `url` is not `http` or `https` with a host.

An unknown item type rejects the manifest instead of being skipped. An
older host refuses a gadget that uses a newer item type.

### Values, stats and actions

- The host reads and writes the keys of a gadget page under
  `gadgets.<gadget id>.<key>`, and the gadget learns about a change
  through `on-setting-changed`, as for any other setting.
- A stored value of the wrong type reads as the default, and a slider
  writes no value outside its range.
- Toggles and choices write on every change. A slider writes when it
  is released or moved by a key. Text and number fields keep a draft
  and write it on Enter, when they lose focus and when the page is
  left. An invalid draft shows a note under the field, and Escape
  restores the stored value.
- Stats and actions go through the gadget's messaging channel, with
  the item's `message` as method name. The payload names the kind of
  item, `{"kind":"stats"}` or `{"kind":"action"}`, since both kinds
  share the method names. Method names that start with `settings_` are
  reserved for these calls. No WIT export exists for them. The Rust
  SDK turns a stats call into `Gadget::stats` and an action call into
  `GadgetEvent::SettingsAction`, and writes the reply shapes below.
- A stats reply is `{"rows": [{"label": "..", "value": ".."}]}`, with
  values the gadget has formatted as strings. Stats load when the page
  appears, after every action and on refresh.
- An action reply is `null`, `{}` or `{"message": ".."}`. The message
  shows under the row, and so does a gadget error. A call without an
  answer after 10 seconds counts as failed. The Rust SDK answers `{}`
  for an action that worked and fails the call with the text of its
  `show_message` for one that did not.
- The button of an action item says its `button` text, or "Run" when
  the item sets none. The same text is the button's accessible name.

### Shortcut presses

A press of a shortcut declared in `[shortcuts]` calls the guest export
`lifecycle.shortcut-pressed(id) -> result<post-action, string>` with
the shortcut's id. The host carries out the returned `post-action`
like the one of a search entry's `execute`; `open-settings` opens the
gadget's section in Settings, and `nothing`, `dismiss` and `keep-open`
do nothing, since a press has no open launcher to change. A gadget
error is logged. The `post-action` enum is defined in the `types`
interface, which `lifecycle` and `search` both use. The Rust SDK's
`Lifecycle` trait gives `shortcut_pressed` a default that answers with
an error, so a gadget without shortcuts implements nothing.

### Out of the schema

Lists with an action per row, and anything a gadget draws itself. A
host page that needs such a row is hand-written. The item types grow
only when a gadget needs a new one.

## Consequences

- A gadget describes its settings page in `manifest.toml` and answers
  the `settings_` items through `Gadget::stats` and
  `GadgetEvent::SettingsAction`. It needs no frontend
  bundle for its settings.
- A mistake in the page fails the manifest load with a message that
  names the section and item.
- A gadget that uses an item type added in a later Torchsnap version
  does not load on an older one.
