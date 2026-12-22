# Failing-Enable Test Gadget Fixture

Test-only WASM gadget whose guest `lifecycle::enable` returns `Err`. Used by
the bridge tests in `crates/torchsnap-gadget-runtime/src/bridge_tests.rs`
to drive the
"guest enable() failed → bridge drops the instance" path (see ADR 0017).

## How the failure surfaces

The guest's `Err` message reaches the host as an `Err` from
`WasmGadgetInstance::enable()`, and the bridge's `Gadget::enable`
implementation uses that signal to tear the just-created instance back
down to `None`.

Every other guest export in this fixture is a no-op copy of the
minimal gadget, since the fixture matters only during `enable()`.

## Rebuilding

This fixture is rebuilt by the same recipe as the minimal gadget:

```sh
just build-test-fixtures
```

See `../minimal-gadget/README.md` for details on when fixtures must be
rebuilt and why the `.wasm` artifact is committed rather than compiled
by CI.
