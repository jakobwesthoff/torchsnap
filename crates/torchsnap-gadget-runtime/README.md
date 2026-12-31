# torchsnap-gadget-runtime

This crate runs WASM gadgets. It compiles a gadget's component, runs it on
wasmtime, implements the host API the gadget calls and keeps the gadget
inside its permissions. A gadget is a WASM component. It describes its UI
as data, and the app draws it. It comes from a `.torchsnap` archive or,
during development, from a plain directory. You'll end up here when you
change what a gadget can call, how its calls are scheduled or how its
component is compiled and cached.

## How it fits together

To the host, a WASM gadget is a `bridge::WasmGadgetBridge`. The bridge
implements the `Gadget` trait of `torchsnap_gadget_services::host_api`,
and the host knows a gadget only through that trait. The bridge compiles
the component when the gadget is first turned on, creates an instance when
the gadget is turned on and drops it when the gadget is turned off. Dropping
the instance frees the gadget's memory.

Compiling runs in a separate process, the compile helper from
`torchsnap-helper-compile`, so the compiler's memory, a crash or a hang
ends with that process. `runtime::WasmRuntime` starts the helper, and
`CachedComponent` keeps the compiled component in a cache on disk. A
gadget that is turned on again loads from that cache instead of
compiling again.

A `runtime::WasmGadgetInstance` holds one running gadget and makes the
calls into it. Before any guest code runs, `interface_gate` refuses a
component that imports an interface its manifest didn't ask for.
`runtime::limits` bounds what an instance may use: its memory, the data
it hands back in one call and the time of each call. A call that runs
past its limit is stopped, and the runtime drops the gadget's instance
as crashed.

The host API comes from the WIT in `gadgets/gadget-sdk/wit`. `bindings`
generates the Rust side of it, and `runtime/host/` implements each
imported interface in a file of its own: opener, HTTP, filesystem, SQL
storage, clipboard and the others. Most of them go through the gadget's
capabilities from `torchsnap-gadget-services`, which decide what the
gadget may do.

Everything that reaches a running gadget, such as an action, a setting
change or a timer tick, goes through its lane in `runtime::lane`. The lane
queues the events, merges the ones that may be merged and feeds them to
the gadget one call at a time from a thread of its own. The gadget sees
its events in order, and the caller doesn't wait while the gadget is busy.

What a gadget shows comes back from its calls as data: the rows of a
search answer, the small card above the results, the content of a view.
Before the host uses any of it, `ui_tree.rs` has
`torchsnap-gadget-ui-host` read and check it. A refused part costs the
gadget only that part. Refused rows count as no answer from the gadget,
and a refused card leaves its rows alone.

## Making a change

To change what a host import does, find its file in `src/runtime/host/`.
Most of what an import may do is decided by the capability it calls, so
a permission rule usually lives in `torchsnap-gadget-services` instead.

To add a host import, add the interface to the WIT in
`gadgets/gadget-sdk/wit` and implement it in a new file under
`src/runtime/host/`. That changes the gadget API, which has rules of its
own; see "Changing the gadget API" in
[gadgets/released-api/README.md](../../gadgets/released-api/README.md#changing-the-gadget-api).

To change how events reach a gadget, start in `src/runtime/lane.rs` and
`src/guest_lane.rs`. To change how components are compiled and cached,
look at `src/runtime/compiler.rs` and `src/runtime/cached_component.rs`.

## Tests

`just test-unit torchsnap-gadget-runtime` runs the unit tests. Many of
them load a small fixture gadget, one directory per fixture under
`tests/fixtures/`. Most fixtures are standalone crates built for
`wasm32-wasip2`. The built `.wasm` of each fixture is committed, so the
tests need no build step. When you change a fixture's source or the WIT,
rebuild them:

```sh
just build-test-fixtures
```

Most tests compile in their own process with `Compiler::InProcess`
instead of starting the compile helper. The `test-support` feature
offers the same to the tests of other crates, and adds
`runtime::clock::FakeClock`, a clock a test moves by hand.

A few tests load the real gadgets of `gadgets/` as built, such as
`tests/bundled_gadget_wasm.rs`. `just test` builds those gadgets first.
A plain `cargo test` doesn't, and then these tests pass with a note for
each gadget that has no build.

## Further reading

- `src/runtime/mod.rs` sketches the runtime, the cached component and
  the instance.
- "Gadget builds in the tests" in
  [docs/development.md](../../docs/development.md#gadget-builds-in-the-tests)
  explains when the tests need built gadgets.
- "One search through the crates" in
  [docs/development.md](../../docs/development.md#one-search-through-the-crates)
  follows a search through the bridge into a gadget's database.
