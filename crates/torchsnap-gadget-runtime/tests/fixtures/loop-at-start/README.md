# Loop-at-start fixture

Test-only component that satisfies the gadget world and loops forever in
the start function of its first core module, so instantiating it never
returns unless the host stops it. It is `../minimal-gadget/minimal_gadget.wasm`
with one function and a `(start)` entry added to that first core module,
the gadget's own, which ends at the first `(@producers` of the text:

    wasm-tools print minimal_gadget.wasm -o minimal.wat
    # in the first core module, after the export of `cabi_realloc`:
    #   (start $spin_forever)
    # and after its last function, before its first `(data`:
    #   (func $spin_forever (type 11) (loop $again (br $again)))
    # where type 11 is the module's `(func)` type
    wasm-tools parse minimal.wat -o loop_at_start.wasm

The function goes last in the module so existing function indices stay as
they are. The directory has no `Cargo.toml`, so `just build-test-fixtures`
skips it; rebuild it by hand after the WIT version of `minimal-gadget`
changes.
