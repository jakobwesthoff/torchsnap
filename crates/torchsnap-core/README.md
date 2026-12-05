# torchsnap-core

The facade and composition root of the Torchsnap host. It has no UI toolkit.
The host is split into crates (ADR 0073), and this crate is where they come
together.

## How it works

Two modules are its own. `gadget_loader` registers the built-in gadgets into
a `GadgetHost` (`register_builtin_gadgets`) and loads the WASM gadgets from
the system, dev and user gadget directories (`load_wasm_gadgets`).
`mascot` is the seasonal mascot draw: a pure function of the time, the time
zone, a random source and the mascot data that the caller reads and passes in.

Everything else is a re-export. `torchsnap_core::settings` is
`torchsnap_settings`, `torchsnap_core::wasm` is `torchsnap_gadget_runtime`,
`torchsnap_core::gadget_host` is `torchsnap_gadget_host` and so on, under the
paths the modules had when they lived here. The app keeps naming them through
this crate. It names `torchsnap_updates`, `torchsnap_control` and
`torchsnap_install` directly, and these three do not depend on this crate.

The crates below this one are listed with their layering in ADR 0073 and in
`docs/development.md`. A crate that needs something from another crate
depends on that crate, never on this one.

## Getting started

1. Build the host over the settings and the frecency store, and register the
   built-in gadgets with the traits the platform provides.

   ```rust
   let mut host = GadgetHost::new(Arc::clone(&settings), Arc::clone(&frecency));
   gadget_loader::register_builtin_gadgets(
       &mut host, &context, app_discovery, settings_discovery, clipboard_marks, scripts,
   );
   ```

2. Load the WASM gadgets.

   ```rust
   let source_registry = gadget_source::source_registry::new_registry();
   let loaded = gadget_loader::load_wasm_gadgets(
       &mut host,
       &collector.log(),
       &source_registry,
       &app_data_dir,
       resource_dir.as_deref(),
       &context,
   )?;
   ```

3. Run the host without a window, as `examples/headless.rs` does.

   ```sh
   cargo run -p torchsnap-core --example headless
   ```
