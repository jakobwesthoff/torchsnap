# newer-api-gadget

Test-only component for the host's recognition of a gadget built for a
newer gadget API than its own. `newer_api_gadget.wasm` is made from
`newer_api_gadget.wat` with `wasm-tools parse`:

    wasm-tools parse newer_api_gadget.wat -o newer_api_gadget.wasm

`just build-test-fixtures` leaves it alone, since it has no crate. It
imports `torchsnap:host/requests@0.999.0` and moves to `1.999.0` when 1.0
is declared: any version above the host's is refused the same way.
