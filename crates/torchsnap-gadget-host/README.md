# torchsnap-gadget-host

This crate holds the gadget host, the one place that owns every gadget. It
registers the gadgets, starts and stops them, and routes searches, actions
and setting changes to them. It's the top layer of the host logic. You'll end
up here when you change how gadgets are loaded, started, searched or told
about their settings.

## How it fits together

The host knows a gadget only through the `Gadget` trait of
`torchsnap_gadget_services::host_api`. A gadget arrives as a
`WasmGadgetBridge` from `torchsnap-gadget-runtime`. `load_gadgets` in
`gadget_loader` registers the gadgets it finds in the gadget directories.
Those are the directory that ships with the app, the checkout's
`gadgets/` in debug builds and the user's own gadget directory.

A gadget never builds its own capabilities. `register_with_caps` builds
the ones a gadget asks for and hands them to the gadget's constructor.
The constructor also gets the gadget's `HostLinks`, its ways back to the
host, which [the gadget host's docs](../../docs/gadget-host.md) describe.

The app builds one `GadgetHost` at start and shares it as
`Arc<GadgetHost>`, without a lock. Once all gadgets are registered,
`initialize_and_start` writes the settings defaults of every gadget, and
`start_gadgets` starts the enabled ones in parallel on the blocking pool.
A gadget that fails to start is kept with its error, so Settings can show
it. The `enabled.<id>` setting turns a gadget on and off. A gadget that
crashes is started again, and repeated crashes turn it off.

`GadgetHost::begin_search` starts the search of one query and
`GadgetHost::run_search` answers it. Behind a prefix that a gadget
claims, that gadget answers alone or shows its view. Without a prefix,
the active gadgets are asked, except those whose manifest turns the
search without a prefix off. Their entries stream back through a
`ResultSink` as each gadget finishes. `execute` runs the action the user
picked on the gadget that owns it.

Setting changes reach the host through `settings_dispatch`, which runs on
a thread of its own. That thread only queues a gadget's change, and the
blocking pool applies it, so a slow start delays no other setting. The
host routes each `gadgets.<id>.*` key to the gadget behind it, and registers
the global shortcuts again when a change affects one.

## Making a change

To change how gadgets are found or registered, start in
`src/gadget_loader.rs`. To change how a gadget starts, stops or retries
a failed start, look at `src/lifecycle.rs`. How often a crashed gadget is
started again is set in `src/restart.rs`. Search, actions and views
live on `GadgetHost` in `src/lib.rs`. To change what the host does with the
effects a gadget answers with, look at `src/effects.rs`.

To try the host without a window, run the headless example. It wires the
same pieces the app does and answers one query on the command line.
Gadgets compile in a helper process, so the example needs the helpers
built in the same cargo call:

```sh
cargo build -p torchsnap-gadget-host --example headless $(tools/list-helpers --cargo-args)
target/debug/examples/headless --data-dir /tmp/headless Settings
```

## Tests

`just test-unit torchsnap-gadget-host` runs the unit tests. They drive
the host with fake gadgets and with fixture gadgets from
`torchsnap-gadget-runtime`, which they compile in the test's own process.
Two of the test files pin texts that gadget authors read:
`src/error_texts.rs` and `src/page_error_texts.rs` hold the full text of
every manifest and settings page error, so a change of the error types
can't reword them unnoticed.

The integration tests in `tests/api_compatibility/` check the gadget API
against the copy of its last release in `gadgets/released-api/`. A change
that breaks the contract fails here until it is accepted on purpose.
Before 1.0 we're less strict: a new minor version is a hard cut. The
runtime then refuses gadgets built for the previous minor, and the check
asks for no accepted breaks. "Changing the gadget API" in
[gadgets/released-api/README.md](../../gadgets/released-api/README.md#changing-the-gadget-api)
explains how.

## Further reading

- `examples/headless.rs` shows the whole setup of the host in one file.
- `crates/torchsnap-app/src/adapters/core.rs` builds the host for the
  app.
- "One search through the crates" in
  [docs/development.md](../../docs/development.md#one-search-through-the-crates)
  follows one keystroke from the launcher through the host to a gadget.
- [docs/gadget-host.md](../../docs/gadget-host.md) explains the rules
  the host follows on the way: the switches, the routes and order of a
  search, setting changes and shortcuts.
