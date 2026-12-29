# app-torchsnap-system-preferences

This gadget puts the pages of your system settings into the launcher, so you
find and open them by name. You'll end up here when you change what these rows
show.

## What it does

The gadget asks Torchsnap for the settings pages when it starts, and publishes
an entry for each. The list takes a moment, and the gadget keeps it. **Rescan
now** on its settings page asks again, for example after a system update added
a page. Below the button the page shows how many it found. A list that fails
shows on the gadget's card in **Settings**, and the pages of the last list stay.

## Making a change

To change what a row shows, look at `catalog` in `src/lib.rs`. `FoundView` there
draws the line below the button.

> [!IMPORTANT]
> Torchsnap counts how often you use an entry by its id, so keep the id the
> host gave each page as the key of its row.

## Tests

`src/tests.rs` runs the gadget against the fakes of the gadget SDK.
