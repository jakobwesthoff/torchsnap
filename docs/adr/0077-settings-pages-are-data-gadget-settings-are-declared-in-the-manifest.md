# 77. Settings pages are data; gadget settings are declared in the manifest

Date: 2026-11-15

## Status

Accepted

Amended by [109. Show a gadget's view on its settings page](0109-show-a-gadget-s-view-on-its-settings-page.md)

Amended by [78. Build gadget UI from layout primitives shared by host and SDK and show one inline view above the results](0078-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk-and-show-one-inline-view-above-the-results.md)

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

`torchsnap_gadget_manifest::page` (`torchsnap_settings::page` re-exports
it) defines the description:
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
history_enabled = true
retention_days = 30

[shortcuts]
open-history = { label = "Open History", default = "CmdOrCtrl+Shift+H" }

[[settings-page.section]]
title = "History"

  [[settings-page.section.item]]
  type = "toggle"
  key = "history_enabled"
  label = "Keep a history"

  [[settings-page.section.item]]
  type = "slider"
  key = "retention_days"
  label = "Keep entries for"
  min = 1
  max = 365
  format = { unit = "day", plural = "days", labels = { "365" = "1 year" } }
  enabled-when = { key = "history_enabled", is = true }

  [[settings-page.section.item]]
  type = "shortcut"
  shortcut = "open-history"

  [[settings-page.section.item]]
  type = "stats"
  id = "stats"
  refresh = true

  [[settings-page.section.item]]
  type = "action"
  label = "Clear history"
  id = "clear-history"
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
  the calculator reads `retention_days` as `u32`, keeps working.
- A `shortcut` item names an id of `[shortcuts]`. Its value lives
  under `gadgets.<gadget id>.shortcut.<shortcut id>`, the key the host
  registers shortcuts from, and its label defaults to the label in
  `[shortcuts]`. It needs no `[settings]` entry, since its default is
  the one in `[shortcuts]`.
- `enabled-when` is one condition table or an array of them. A
  condition is `{ key, is = <value> }` or `{ key, is-not = <value> }`.
  The item is enabled when every condition holds against the current
  values; numbers compare by value, so `1` equals `1.0`.
- In the model the `id` of a stats item is its `source` and the `id` of an
  action item is its `action`, since host pages name core calls there.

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
  label; an item `id` outside the id rule or used twice on the page; a link whose `url` is not `http` or `https` with a host.

An unknown item type rejects the manifest instead of being skipped. An
older host refuses a gadget that uses a newer item type.

### Values, stats and actions

- The host reads and writes the keys of a gadget page under
  `gadgets.<gadget id>.<key>`, and the gadget learns about a change
  through the `setting-changed` event of `gadget-events.update`, as for
  any other setting.
- A stored value of the wrong type reads as the default, and a slider
  writes no value outside its range.
- Toggles and choices write on every change. A slider writes when it
  is released or moved by a key. Text and number fields keep a draft
  and write it on Enter, when they lose focus and when the page is
  left. An invalid draft shows a note under the field, and Escape
  restores the stored value.
- Stats and actions go to the gadget by the item's `id`, which is unique
  on the page and uses lowercase letters, digits and inner hyphens. A
  stats item calls the gadget's `gadget-events.stats` with a
  `stats-request` that names the item, and the gadget answers with a
  `ts.facts` tree of label and value pairs, with values the gadget has
  formatted as strings. An action item delivers the `settings-action(item)`
  event to `gadget-events.update`. The Rust SDK turns the first into
  `Gadget::stats` and the second into `GadgetEvent::SettingsAction`.
  Stats load when the page appears, after every action and on refresh.
- A settings action of a WASM gadget that worked has no `show-message`
  effect. The first `show-message` effect of an action is its failure: the page shows the
  text in red under the row, and it stays until the next run. A blank
  text becomes "The settings action failed". A gadget error shows the
  same way. A call without an answer after 10 seconds counts as failed
  ("The gadget did not answer in time"), and a stats call has the same 10
  seconds. The call goes on in the gadget, and ADR 97 says what happens to
  its effects.
- A native gadget's settings action answers with a `SettingsActionReply`
  (`torchsnap-host-api`, `gadget_contract.rs`), which has `notice:
  Option<String>` beside `message`. The page shows a notice as the plain
  note under the action, which fades after a few seconds; a `message`
  beside it wins and is the failure. Only native gadgets set a notice: the
  gadget API has no notice, and the bridge answers a WASM gadget's action
  with `message` alone. The application and the system settings gadgets
  use it for their rescan ("Found 3 settings panes"). A notice for a WASM
  gadget is a change of the gadget API (an effect or a field of the
  reply).
- The button of an action item says its `button` text, or "Run" when
  the item sets none. The same text is the button's accessible name.

### Shortcut presses

A press of a shortcut declared in `[shortcuts]` delivers the
`shortcut(id)` event to `gadget-events.update`, with the shortcut's id.
The host honours the `open-view`, `open-settings`, `rerun-query`,
`report-problem` and `clear-problem` effects of the answer; `open-settings` opens the
gadget's section in Settings, and the other effects, which need an open
launcher, are dropped with a warn record. A gadget error is logged. A
gadget without shortcuts handles no `shortcut` event.

### Out of the schema

Lists with an action per row, and anything a gadget draws itself. A
host page that needs such a row is hand-written. The item types grow
only when a gadget needs a new one.

## Consequences

- A gadget describes its settings page in `manifest.toml` and answers
  the stats and action items through `Gadget::stats` and
  `GadgetEvent::SettingsAction`. It needs no frontend
  bundle for its settings.
- A mistake in the page fails the manifest load with a message that
  names the section and item.
- A gadget that uses an item type added in a later Torchsnap version
  does not load on an older one.
