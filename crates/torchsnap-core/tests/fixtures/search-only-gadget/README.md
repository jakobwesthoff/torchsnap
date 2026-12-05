# Search-only Test Gadget Fixture

Exports `lifecycle`, `search` and `gadget-events`. Tests use it to prove that a component answers searches and actions with only these exports.

Build with `just build-test-fixtures`; the committed `.wasm` next to this file
is the artifact the tests load.
