# torchsnap-gadget-host

The gadget host: the one authority over the lifecycle of every gadget, native
and WASM. A `GadgetHost` is shared as `Arc<GadgetHost>` and needs no lock,
since each field is immutable after start or uses interior mutability.

## How it works

`GadgetHost` is the single entry point for:

- registration of a gadget with the capabilities it requests
  (`register_with_caps`), which builds a slot for it;
- settings initialisation, in two phases: synchronous defaults first, then the
  parallel enable of all gadgets on the blocking pool;
- turning a gadget on and off through the `enabled.<id>` key, and the failure
  a gadget's `enable` reported (`enable_failures`);
- the change dispatch of settings to a gadget, serialised per gadget by the
  `CoalescingDispatcher` of `torchsnap-settings` (`settings_dispatch`);
- the global shortcuts of all gadgets, registered and re-registered when a
  setting changes;
- search routing: matching with nucleo and by prefix, and the entries and
  inline views of all gadgets merged into one answer;
- executing an action and routing a message to the gadget that owns it;
- shutdown, which disables all gadgets.

`lifecycle` holds starting a gadget, applying a change of its `enabled.<id>`
setting and retrying a failed start. `search_refresh` decides when a gadget
may refresh its search results (the `rerun-query` effect): one run per gadget
in a window of 250 ms, and none while the gadget answers a keystroke.

The host knows a gadget only through the contract of `torchsnap-host-api`. A WASM
gadget arrives as the bridge of `torchsnap-gadget-runtime`, a native one as a
module of `torchsnap-builtin-gadgets`, and `gadget_loader` registers both:
`register_builtin_gadgets` the built-in gadgets, `load_wasm_gadgets` the WASM
gadgets from the system, dev and user gadget directories.

The `test-support` feature exposes `GadgetHost::bundled_dev_ids` to the tests
of other crates. Only dev-dependencies enable it. The time limit of a
gadget's database migrations is `ProvisioningContext::migration_limit`; the app
passes `MIGRATION_TIMEOUT`.

## Getting started

1. Create the host over the settings store and the frecency store, and give
   it the console handle before the first gadget is registered.

   ```rust
   let mut host = GadgetHost::new(Arc::clone(&settings), Arc::clone(&frecency));
   host.set_console(collector.log());
   ```

2. Register the gadgets, then start them.

   ```rust
   gadget_loader::register_builtin_gadgets(&mut host, &context, /* ... */);
   host.start_gadgets();
   ```

3. Search and execute through the shared host, and disable all gadgets at quit.

   ```rust
   host.disable_all();
   ```

4. Run the host without a window, as `examples/headless.rs` does.

   ```sh
   cargo run -p torchsnap-gadget-host --example headless
   ```
