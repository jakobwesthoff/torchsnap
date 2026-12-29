# app-torchsnap-launcher

This gadget puts your installed applications into the launcher, so you start
them by name. You'll end up here when you change what these rows show or when
the list is read again.

## What it does

The gadget asks Torchsnap for the applications when it starts, and publishes an
entry for each. <kbd>Enter</kbd> opens the application, and the second action
reveals its file.

To pick up what you install or remove, a search asks for the list again once it
is 5 minutes old. **Rescan now** on the settings page asks at once, and the page
shows below the button how many applications it found. A list that fails shows
on the gadget's card in **Settings**, the last list stays, and a search tries
again after 30 seconds.

## Making a change

To change what a row shows or does, look at `catalog` in `src/lib.rs`. To change
when a search asks for the list again, look at `query` there. `FoundView` draws
the line below the button.

> [!IMPORTANT]
> Torchsnap counts how often you use an entry by its id, so keep the id the
> host gave each application as the key of its row.

## Tests

`src/tests.rs` runs the gadget against the fakes of the gadget SDK, and moves
the SDK's clock to reach the two intervals.
