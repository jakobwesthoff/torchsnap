# Prefix-without-search Test Gadget Fixture

Exports `lifecycle` and `gadget-events`, and describes the prefix `ps:`, but has no `search` export. Tests use it to
prove that the host refuses to enable a gadget whose prefix no `search` could answer.

Build with `just build-test-fixtures`; the committed `.wasm` next to this file
is the artifact the tests load.
