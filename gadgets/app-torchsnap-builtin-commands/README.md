# app-torchsnap-builtin-commands

This gadget puts Torchsnap's own commands into the launcher, such as
**Quit Torchsnap** and **Settings**. You'll end up here when you change one of
these entries or add one.

## What it does

Each entry asks Torchsnap to run one app command. The launcher leaves out
**Developer Tools** while the developer tools are turned off.

You can't turn this gadget off in Settings, because the `always_on` list in
`gadgets/bundled.toml` names it.

## Making a change

The entries are in `catalog` in `src/lib.rs`, and the `Command` enum says
what each one runs. To add an entry for a command Torchsnap already offers,
add both and name the command under `[permissions] app-commands` in
`manifest.toml`. For a new command, extend the `app-commands` interface of the
gadget API first.

## Tests

`src/tests.rs` runs the gadget against the fakes of the gadget SDK.
