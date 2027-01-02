# torchsnap-install

This crate installs, replaces and uninstalls the gadgets a user adds as
`.torchsnap` archives. Every archive arrives through one queue, whatever
the entry point: the settings picker, the drop zone, a file Finder opens or
the command line. You'll end up here when you change what the install
review shows, which installs are allowed, or what an install or uninstall
does on disk.

## How it fits together

The set of loaded gadgets is fixed once the app has started, so no change
takes effect before the next start. `PendingChanges` records every install,
replace and uninstall since the start. That way the next decision and the
Gadgets page see what happened a moment ago, not the state at start.

An install goes through the `InstallQueue` in three steps:

1. The queue takes a request. `submission.rs` holds the entry points and
   `intake.rs` turns what each one delivers into an absolute archive path.
2. `StagingArea` copies the archive into a directory the app owns and opens
   the copy, which checks the zip and parses the manifest. Everything after
   this works on the copy, so the file the user picked can't change what
   gets installed.
3. The queue offers a review of the gadget's permissions. On confirmation,
   `GadgetInstaller` publishes the archive as `gadgets/<id>.torchsnap`. A
   replace renames the new copy over the old archive, so a running gadget
   keeps reading the file it opened.

The queue exists before the app is ready, since macOS can hand over a
double-clicked file at any moment. Until `start` gives it what it needs to
install, it only buffers what arrives.

`decision.rs` decides whether an install or uninstall may go ahead. It
combines how a gadget was registered at start (`RegisteredGadgets`) with
the pending changes. For example, it refuses to replace or uninstall a
bundled gadget, which ships with the app, or a dev gadget, which a debug
build loads from the repository.

An uninstall removes the archive and leaves a marker. The gadget keeps
running until the app quits, so its data, compiled code, cached icons,
settings and usage history go at the next start. `process_uninstall_markers`
does that before any gadget loads.

> [!IMPORTANT]
> Profiles of releases up to 0.19.0-beta.1 can still hold the files of an older
> clipboard history, with copies that nothing shows any more. The start deletes
> them in `native_clipboard_history.rs`, so keep that step while such profiles
> can still be updated.

This crate draws nothing and doesn't know the platform. The app wires it up
in `crates/torchsnap-app/src/adapters/install.rs`: it starts the queue,
runs the start-up steps and implements `ProvenanceSource` over the
platform, so the review can say where a downloaded archive came from. The
review window lives in `crates/torchsnap-app/src/windows/settings/install/`.

## Making a change

To change what the review lists, start in `review.rs`, which holds one item
per grant. `permission_groups.rs` groups the grants by what they touch, in
the words the review and the gadget cards show.

To change which installs or uninstalls are allowed, change
`decide_install` or `decide_uninstall` in `decision.rs`.

To add an entry point, add a function to `submission.rs`. If it delivers a
new kind of input, teach `intake.rs` to turn it into an archive path.

To change what an uninstall removes, look at `process_uninstall_markers` in
`archive_ops.rs`.

## Tests

The tests are unit tests next to each module, and
`just test-unit torchsnap-install` runs them. The decisions are pure
functions, so each combination of registration and pending change has a
test of its own in `decision_tests.rs`. The same goes for every transition
of `PendingChanges`, which `pending.rs` lists as a table.

## Further reading

- The module docs at the top of `src/lib.rs` walk through the install and
  uninstall steps.
