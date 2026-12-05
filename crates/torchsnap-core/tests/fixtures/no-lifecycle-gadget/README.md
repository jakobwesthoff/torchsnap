# No-lifecycle Test Gadget Fixture

Exports `search` only. Tests use it to prove the host refuses a component without the required `lifecycle` export and names the interface.

Build with `just build-test-fixtures`; the committed `.wasm` next to this file
is the artifact the tests load.
