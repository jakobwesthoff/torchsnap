# Loop-at-start fixture

Test-only component that satisfies the gadget world and loops forever in
the start function of its first core module, so instantiating it never
returns unless the host stops it. It is `../minimal-gadget/minimal_gadget.wasm`
with one function and a `(start)` entry added to the `wit-component-shim-module`:

    wasm-tools print minimal_gadget.wasm -o minimal.wat
    # add before the module's `(@producers`:
    #   (func $spin_forever (loop $again (br $again)))
    #   (start $spin_forever)
    wasm-tools parse minimal.wat -o loop_at_start.wasm

The function goes last in the module so existing function indices stay as
they are. The directory has no `Cargo.toml`, so `just build-test-fixtures`
skips it; rebuild it by hand after the WIT version of `minimal-gadget`
changes.
