# torchsnap-gadget-runtime

The runtime for WASM gadgets: loading a gadget's component, the wasmtime
host, the host API the guest calls and the rules that keep a guest inside
its permissions. A gadget carries a WASM component as its backend and has
no frontend (ADR 0035). It loads from a `.torchsnap` archive or, in
development, from a plain directory.

## How it works

`runtime::WasmRuntime` is the stateless service that compiles a component and
instantiates it. A `CachedComponent` wraps it with a cache on disk and
`acquire` and `release`, so a gadget that is off keeps no compiled code in
memory.

A compile runs in the compile helper, `torchsnap-helper-compile`, which
the runtime starts for each cache miss and which exits when it has
answered, so the compiler's memory goes with it. The WASM streams from
the gadget source to the helper, and the compiled component from the
helper into the cache file, so the app holds neither. `runtime::Compiler` says
where the helper is: `Compiler::bundled()` finds it next to the running
executable. At most four compiles run at once, and one may take
`GuestLimits::compile` (120 s). A helper that cannot be started, or that
was built with another engine configuration, fails the gadget's start with
a text that asks for a reinstall; a crash or a timeout fails it with the
reason. The `test-support` feature adds `Compiler::InProcess`, which
compiles in the test's own process. A `WasmGadgetInstance` owns the wasmtime `Store` and the guest and
runs its calls. `bridge::WasmGadgetBridge` is the host-side face of a gadget.
It compiles the component when the gadget is registered, instantiates it on
enable, drops it on disable and implements the `Gadget` trait of
`torchsnap_gadget_services::host_api`, so a WASM gadget takes part in the host like a native
one.

`bindings` holds what wasmtime's `bindgen!` generates from the WIT of
`gadgets/gadget-sdk/wit`, and `runtime::host` the implementations of each
imported interface: opener, HTTP, filesystem, command, clipboard, SQL storage,
website metadata and the others. Each one asks the capability of
`torchsnap_gadget_services::caps` and maps its error to the WIT error of the guest.
`interface_gate` refuses a component that imports an interface its manifest
did not ask for, before any guest code runs.

A guest call never blocks the launcher. `runtime::lane` queues and merges the
events of a gadget or of a view session and knows nothing of wasmtime.
`guest_lane` is its target over a real instance, and `native_ui` is the target
for a native gadget's views. What a call answers passes the model crate's
validator first (`ui_tree`, `view_images`, `view_markdown`). `judge` decides
which effects of a call that no user waits for the host honours, and
`published_catalog` keeps the entries a gadget publishes to be matched
without calling it.

The manifest of a gadget is in `torchsnap-gadget-manifest`. `manifest` names
its items where the host finds them and adds the prefix rules for a gadget's
code.

The `test-support` feature adds `runtime::clock::FakeClock`, a clock a test
moves by hand. Only dev-dependencies enable it. The timers of a gadget run
on `torchsnap_base::recurring::RecurringWork`; its `ManualTime` is the hand
that tests use. The
tests load the gadgets under `tests/fixtures/`, which `just
build-test-fixtures` builds.

## Getting started

1. Create the runtime once per app, with the compile helper next to the
   app's executable.

   ```rust
   let runtime = WasmRuntime::new(Compiler::bundled()).context("create the WASM runtime")?;
   ```

2. Build the bridge of a gadget over its source and register it with the host.

   ```rust
   host.register_with_caps::<WasmGadgetBridge, _>(/* id, cap requests, ... */)
   ```

3. Test a call of a gadget against a fixture component. The fixtures live
   in `tests/fixtures/<name>-gadget/`, and `just build-test-fixtures` builds
   them.

   ```rust
   const MINIMAL: &[u8] = include_bytes!("../../tests/fixtures/minimal-gadget/minimal_gadget.wasm");
   ```
