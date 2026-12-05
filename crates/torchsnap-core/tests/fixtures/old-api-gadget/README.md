# old-api-gadget

Test-only component for the host's recognition of a gadget built for an
older gadget API. `old_api_gadget.wasm` is made from
`old_api_gadget.wat` with `wasm-tools parse`:

    wasm-tools parse old_api_gadget.wat -o old_api_gadget.wasm

`just build-test-fixtures` leaves it alone, since it has no crate.
