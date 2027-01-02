# 29. Let a gadget read its own settings and learn of each change

Date: 2026-04-08

## Status

Accepted

## Context

The user changes a gadget's settings on its page in Torchsnap's Settings
(ADR 28). The host, which is Torchsnap as seen from a gadget, draws that
page and stores the values in its own settings file.

The gadget works with these values. The calculator, for example, needs to
know for how many days it keeps its history. Some gadgets also have to act
when a value changes: when the user shortens the time the clipboard history
keeps its entries, the gadget deletes the entries that are now too old.

## Decision

**A gadget reads a setting by calling the host, and the host tells it about
each change with an event.**

To read, the gadget calls `settings.get` with the name the setting has in
its manifest, such as `retention_days`. The host adds the prefix
`gadgets.<gadget id>.` and looks up that key. A gadget can therefore not
reach the settings of another gadget.

The answer is the value as JSON text, or `none` when the setting was never
set, neither by a default in the manifest nor by the user.

When a value changes, the gadget gets the event `setting-changed` with the
name and the new value. Changes that follow each other quickly are merged
first, so a gadget hears the last value of a series and not every step
(ADR 25).

## Consequences

- A gadget that is turned off gets no events. It has to read the settings
  it depends on when it starts.
- The host does not check the type of a value it hands out. The SDK's
  `settings::get` answers `None` for a value that does not have the type
  the gadget asked for, so the gadget needs a fallback.
