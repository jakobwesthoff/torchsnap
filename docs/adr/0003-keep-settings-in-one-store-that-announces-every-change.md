# 3. Keep settings in one store that announces every change

Date: 2026-03-24

## Status

Accepted

## Context

What the user changes in Settings usually takes effect in another part of
Torchsnap. A new keyboard shortcut for the launcher has to be registered
with the system. Turning on the control channel, through which other
programs drive Torchsnap, has to open its socket. A gadget has to hear when
one of its own settings changes.

So these parts need one place that holds the settings, and a way to learn of
a change without knowing who made it.

## Decision

**All settings are in one file, and the app reads and writes it through one
store.** The file is `settings.json`, a flat JSON object. Its keys are names
with dots that say what a setting belongs to, such as
`control_channel.enabled`, or `gadgets.<id>.<key>` for a setting of a
gadget. Each part of a name that Torchsnap chooses is written in snake_case,
like all JSON of the app.

The store reads the file at start and keeps the values in memory. Code
reaches it through the trait `SettingsStore`, so a test can use a store
without a file.

**One table describes the settings of the host**, which is Torchsnap
without its gadgets. Each entry has the key, the type of the value and a
default. The default holds while the file has no value for the key, or one
of the wrong type. The launcher's global shortcut is the exception: with a
value of the wrong type, the launcher has no shortcut. The table is
`settings/keys.rs` in `torchsnap-base`. The settings of a gadget are not in
it, as its manifest declares them (ADR 28).

**A change is announced.** Whoever changes a value asks the store to
announce the key. The store then sends the key with its new value to
everybody who subscribed. Code that needs only one key, such as the control
channel, watches that key through `SettingsNotifier`.

Changing a value, saving the file and announcing the change are separate
calls. So Torchsnap can fill in missing defaults at start without telling
anybody about a change.

## Consequences

- Code that changes a setting has to save and announce it. Otherwise the
  change is lost at the next start, or nobody acts on it.
- An edit of the file while Torchsnap runs has no effect, and the next save
  writes over it.
- A new setting of the host is a new entry in the table, with its default.
