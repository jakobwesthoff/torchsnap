# previous-api-gadget

Test-only component for the host's refusal of a gadget built for an
older gadget API than its own, which exports interfaces that API still
had.
`previous_api_gadget.wasm` is made from `previous_api_gadget.wat` with
`wasm-tools parse`:

    wasm-tools parse previous_api_gadget.wat -o previous_api_gadget.wasm

`just build-test-fixtures` leaves it alone, since it has no crate. It
stays at 0.7.0 when the host moves on: any minor before the host's is
refused the same way.
