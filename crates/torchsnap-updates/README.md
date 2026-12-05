# torchsnap-updates

Torchsnap's own updater and the welcome state. It reads the same feed,
trusts the same minisign key and installs the same `Torchsnap.app.tar.gz`
as the `tauri-plugin-updater` of the 0.16.x releases, so both generations
update from one release (ADR 0079).

## How it works

The state machine and the update window know `backend::UpdateBackend`,
never the engine behind it. `engine::FeedBackend` is the backend built
from `feed`, `verify`, `download` and `extract`. Replacing the running
bundle goes through `backend::BundleSwap`, which the app implements over
`torchsnap-platform`.

`state::UpdateMachine` holds the phase of an update (`Phase`) and
announces every transition through `UpdateConfig::events`. `schedule`
decides when an automatic check is due, `location` which install
locations can replace themselves, `release_notes` what the update window
shows and `marker` the "show launcher after update" marker. `welcome`
holds the first-run state: the revision of the welcome the user finished
and what its last step stores.

## Getting started

1. Build the production backend over a bundle swap that implements
   `BundleSwap`. It reads the feed from `TORCHSNAP_UPDATE_FEED` when that
   is set.

   ```rust
   let swap = Arc::new(PlatformBundleSwap::new(platform.bundle.clone()));
   let backend = Arc::new(FeedBackend::from_environment(swap)?);
   ```

2. Give the backend, the settings store, a data directory and the check
   context to an `UpdateConfig`, and the config to an `UpdateMachine`.

   ```rust
   let mut config = UpdateConfig::new(backend, settings, data_dir, context);
   config.events = Box::new(move |event| { /* tell the windows */ });
   let machine = UpdateMachine::new(config);
   ```

3. Show a failed phase with the sentence this crate words for it.

   ```rust
   let sentence = torchsnap_updates::failure_sentence(&error);
   ```

The `test-update-trust` feature lets the updater trust the key in
`TORCHSNAP_UPDATE_PUBKEY` and an http feed on 127.0.0.1, for the local
update rehearsal. A release is never built with it.
