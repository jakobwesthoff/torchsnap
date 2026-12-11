# torchsnap-install

Installing, replacing and uninstalling user gadgets. Every
install arrives through one queue, whatever the entry point is: the
settings picker, the drop zone, Finder or the command line.

## How it works

`InstallQueue` takes a request, `StagingArea` copies the archive into a
staging directory and opens the copy (`ArchiveSource::open` validates the
zip and parses the manifest), and the queue offers a review. The review
(`review`, `permission_groups`) lists what the gadget asks for in words a
person reads, grouped by what it touches. On confirmation
`GadgetInstaller` publishes the archive as `gadgets/<id>.torchsnap`; a
replace renames the new copy over the old archive, so a loaded gadget
keeps reading the file it opened.

The set of loaded gadgets is frozen after start, so every change is
recorded in `PendingChanges` and takes effect at the next start. An
uninstall removes the archive and leaves a marker. `archive_ops::process_uninstall_markers`
deletes the gadget's state, settings and usage history at the next start,
before any gadget loads.

`decision` decides from the registry (`RegisteredGadgets`) and the pending
changes which installs and uninstalls are allowed. `provenance` reads the
macOS extended attributes that say where a downloaded archive came from.

## Getting started

1. Run the start-up steps before the gadget host starts. They finish the
   uninstalls of the last session and take the marker that reopens
   Settings. `StagingArea::sweep` clears the staging directory.

   ```rust
   let paths = InstallPaths::new(app_data_dir, app_cache_dir);
   let removed = process_uninstall_markers(&paths, settings)?;
   let reopen_settings = take_reopen_marker(&paths)?;
   ```

2. Create the installer and start the queue.

   ```rust
   let installer = GadgetInstaller::new(InstallPaths::new(app_data_dir, app_cache_dir), registered);
   let queue = Arc::new(InstallQueue::new());
   let buffered = queue.start(QueueContext {
       installer: Arc::clone(&installer),
       staging: StagingArea::new(app_cache_dir.join(STAGING_DIR)),
       platform,
       own_dirs: app_dirs.own_dirs(),
   });
   process_in_background(&queue, buffered);
   ```

3. Hand an archive to the queue with `submit_picked`, `submit_inputs` or
   `submit_command_line`, and show the review the queue publishes.
