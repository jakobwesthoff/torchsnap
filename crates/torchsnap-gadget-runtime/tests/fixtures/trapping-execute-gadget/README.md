# Trapping-Execute Test Gadget Fixture

Test-only WASM gadget that panics when `gadget-events.update` brings it an
action. A panic in a wasm guest executes an `unreachable` instruction, so
the host gets a trap, not the `Err` string a guest returns on purpose. The
bridge test suite uses it to pin the text a trap during an action reaches the
launcher footer with.

Every other guest export is a no-op copy of the minimal gadget.

## Rebuilding

Rebuilt by `just build-test-fixtures`. See `../minimal-gadget/README.md`
for when fixtures must be rebuilt and why the `.wasm` artifact is
committed.
