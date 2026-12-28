# app-torchsnap-system-commands

This gadget puts the commands of your computer into the launcher, such as
**Lock Screen** and **Restart**. You'll end up here when you change one of these
entries or add one.

## What it does

The gadget asks Torchsnap which actions the computer offers and lists an entry
for each. Where there are none, it lists nothing. Running an entry starts the
action and waits until the system took it on. The launcher then closes, or shows
in its footer what went wrong.

## Making a change

The entries are in `ENTRIES` in `src/lib.rs`. To add an entry for an action
Torchsnap already offers, add a row there and name the action under
`[permissions] system-actions` in `manifest.toml`. For a new action, extend the
`system-actions` interface of the gadget API first.

> [!IMPORTANT]
> Torchsnap counts how often you use an entry by its id, so keep the ids of the
> entries that exist.

## Tests

`src/tests.rs` runs the gadget against the fakes of the gadget SDK.
