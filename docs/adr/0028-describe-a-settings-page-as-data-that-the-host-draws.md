# 28. Describe a settings page as data that the host draws

Date: 2026-04-08

## Status

Accepted

## Context

Every gadget has a page in Torchsnap's Settings, where the user changes its
settings, such as how many days the calculator keeps its history. Which
settings there are is up to the gadget, so the gadget has to say what stands
on its page.

A gadget is a WASM component that runs apart from the app (ADR 197), and
the settings window runs no gadget code to draw a page. The host, which is
Torchsnap as seen from a gadget, therefore needs a description it can draw,
and it has to know which values the user may pick.

## Decision

**A gadget declares its settings page in its manifest, and the host draws
it.** The manifest is the TOML file that describes the gadget. Its
`[settings-page]` table holds sections, and a section holds items. An item
is one entry of the page, for example a switch or a slider:

```toml
[settings]
retention_days = 30

[[settings-page.section]]
title = "History"

  [[settings-page.section.item]]
  type = "slider"
  key = "retention_days"
  label = "Keep entries for"
  min = 1
  max = 365
```

`[settings]` is the only place that declares a setting and its default. An
item refers to it by `key`. An item for a keyboard shortcut names an entry
of `[shortcuts]` in the same way.

The default also decides the type of the value. An item whose default is a
whole number stores whole numbers only, so a gadget that reads
`retention_days` as an integer never finds `30.0` there. When the stored
value has the wrong type, the page shows the default.

One renderer draws the pages of all gadgets. Pages of the host that need
nothing else, such as Appearance, use the same description and the same
renderer. A host page that needs more, such as a list with an action in
each row, is written by hand.

Most items hold a setting. A `stats` item shows figures instead, such as
the number of stored calculations. The host asks the gadget for them when
the page appears, after each action and, where the item has a Refresh
button, when the user presses it. The answer is for display only. When none
comes within 10 seconds, the page says so under the item. An `action` item
is a button that runs code of the gadget (ADR 183).

A new item type is added only when a gadget needs one. What no item type
can show goes into a view on the page, which the gadget describes and the
host draws as well (ADR 30).

### The manifest is checked when it loads

The host compares the page with `[settings]` and `[shortcuts]` and refuses
the whole manifest when something does not fit. These are the main rules:

- An item has only the fields of its type, so a misspelt `step` is an error
  and is not ignored.
- The setting of an item is declared, and its default fits the item. The
  default of a slider, for example, is a number within the slider's range.
- A setting belongs to one item at most.
- An unknown item type is an error. The host does not skip the item.

The docs site lists
[all item types, their fields and the rules](https://docs.torchsnap.app/development/gadget-ui/settings-panels/).

## Consequences

- A mistake in the page keeps the gadget from loading. The message names
  the place, such as `section 1 "History", item 1 (slider
  "retention_days")`.
- A gadget that uses an item type of a newer Torchsnap does not load in an
  older one.
- A gadget without `[settings-page]` still has a page, with its name, its
  description and, unless it is always on (ADR 176), its switch.
- A new item type needs a case in `Item`, its rules and its reading from
  TOML (`page.rs` and `settings_page.rs` of `torchsnap_gadget_manifest`),
  and its drawing in the settings window's `PageView`.
