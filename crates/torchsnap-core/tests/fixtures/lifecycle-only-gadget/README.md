# Lifecycle-only Test Gadget Fixture

Exports `torchsnap:gadget/lifecycle` and no other interface. Tests use it to prove the host loads a component that implements only the required export.

Build with `just build-test-fixtures`; the committed `.wasm` next to this file
is the artifact the tests load.
