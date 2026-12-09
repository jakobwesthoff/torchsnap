# torchsnap-helper-compile

The compile helper. It compiles the WASM of a gadget component into the
bytes of a compiled component in a process of its own, so that the
compiler's memory and any crash or hang of it stay out of the app. The
helper mechanism it plugs into is `torchsnap_base::helper`.

## How it works

The library holds the helper kind `Compile` and its identity,
`EngineHash`: the precompile compatibility of the wasmtime engine as hex.
Its request and answer messages are empty: the WASM is the request's
payload, and the compiled component the answer's. `engine_config()`
is the one wasmtime configuration of the app and of the helper; the app's
`WasmRuntime` builds its engine from it too, so both report the same
hash and the app maps what the helper compiled. `compile` runs
`Engine::precompile_component`.

The binary `torchsnap-helper-compile` serves `CompileServer`, which builds
an engine from `engine_config()` and answers each request with
`compile`. Its `main` is one call of `torchsnap_base::helper::serve`.

`ANSWER_COMPONENT` is a component of 142 bytes whose export `answer`
returns 42, for checks that compile, map and call one.

## Getting started

- `src/lib.rs`: the kind, the configuration and the server.
- `src/main.rs`: the binary.
- `tests/helper_bin.rs`: the built binary, started through the
  supervisor.
