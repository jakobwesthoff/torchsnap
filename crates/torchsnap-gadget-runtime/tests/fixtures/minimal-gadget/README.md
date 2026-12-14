# The minimal test gadget

This directory holds a test gadget: a WASM component that implements
every export of the gadget world and does as little as it can in each.
The runtime and gadget host tests use it where they need a real component
without behaviour of its own. You'll end up here when you change the WIT
world, or when a test of yours needs a component to load.

## How the tests use it

The tests load the committed `minimal_gadget.wasm`, not the source. Some
embed it with `include_bytes!` and compile it directly. Others open this
directory as a gadget source, or copy `manifest.toml` and the `.wasm` into
a temporary gadget directory, so they get a component together with its
manifest. Its users are the unit tests of `torchsnap-gadget-runtime` and
the gadget loader tests of `torchsnap-gadget-host`.

`src/lib.rs` binds the WIT world under `gadgets/gadget-sdk/wit/` with
`wit-bindgen` directly, without the SDK. `enable` writes one log record,
so a test can follow a gadget's log call from the import to the console.
Every other export answers with an empty result or an error.

## When to rebuild it

The `.wasm` needs a rebuild after a change to the WIT world, to
`src/lib.rs`, or to the `wit-bindgen` version in `Cargo.toml`. A new
gadget API version is such a change too, and it also changes the `api`
line of `manifest.toml`. From the repository root:

```sh
just build-test-fixtures
```

The recipe builds every fixture under `tests/fixtures/` that has a
`Cargo.toml`, for `wasm32-wasip2`, and copies each component to the file
its manifest names. The rebuilt `.wasm` belongs in the same commit as the
change that needed it. `just test-affected torchsnap-gadget-runtime` then
runs every test that loads it, the gadget host's included.

`../loop-at-start/` is a copy of this component with a start function
added by hand. It has no `Cargo.toml`, so the recipe skips it, and its
README says how to make it again after this component changes its WIT
version.

## Why the `.wasm` is committed

The tests read the component as a file, and neither `just test` nor CI
builds the fixtures. So the `.wasm` in the repository is what every test
run loads, on every machine, and a fixture changes only when someone
rebuilds it on purpose.

## Further reading

- The [torchsnap-gadget-runtime README](../../../README.md) explains the
  runtime these tests exercise.
