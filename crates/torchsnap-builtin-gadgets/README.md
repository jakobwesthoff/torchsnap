# torchsnap-builtin-gadgets

The gadgets compiled into Torchsnap, and the traits they need from the
operating system. The gadget contract they implement is in
`torchsnap_gadget_services::host_api` and is re-exported here, so a caller can name it
through `gadgets`.

## How it works

Five gadgets, one module each:

- `commands`: the always-available commands Quit, Settings and Developer
  Tools.
- `system_commands`: lock screen, sleep, restart, shutdown, log out, the
  appearance toggle, empty trash, the screen saver and eject disc, as far as
  `SystemActions` has them on this system, which it also runs them through.
- `app_launcher`: the installed applications as searchable entries. It
  discovers and launches them through `InstalledApps`, keeps them in memory
  and refreshes them in the background every 5 minutes. A search within 30 seconds
  of a failed refresh starts no new one.
- `system_preferences`: the panes of the system settings app as entries, from
  `SettingsDiscovery`.
- `clipboard`: a clipboard manager. A watcher thread records every clipboard
  change in all of its formats into SQL and file storage, and a view browses
  and pastes the history. `ClipboardOrigin` tells the watcher which
  content to skip.

`ports` holds the traits these gadgets take: `InstalledApps`,
`SettingsDiscovery`, `ClipboardOrigin` and `SystemActions`. The embedding
application implements them over the operating system and hands them to
`register_builtin_gadgets` of `torchsnap-gadget-host`. This crate links no
operating system framework itself.

## Getting started

1. Implement the ports in the embedding application. The app does it
   over `torchsnap-platform` in `adapters/system.rs`.

   ```rust
   impl SystemActions for PlatformSystemActions {
       fn available(&self) -> Vec<SystemAction> {
           // ...
       }

       fn run(&self, action: SystemAction) -> anyhow::Result<()> {
           // ...
       }
   }
   ```

2. Hand them to the registration, which builds each gadget with the
   capabilities it requests.

   ```rust
   gadget_loader::register_builtin_gadgets(
       &mut host, &context, app_discovery, settings_discovery, clipboard_origin, system_actions,
   );
   ```

3. Add a native gadget by writing a module that implements `Gadget` and
   `Search`, and register it in `torchsnap-gadget-host`'s `gadget_loader`.
