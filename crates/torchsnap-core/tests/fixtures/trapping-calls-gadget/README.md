# Trapping-Calls Test Gadget Fixture

Test-only WASM gadget whose guest exports panic on demand. A panic in a
wasm guest executes an `unreachable` instruction, so the host gets a
trap, not the `Err` string a guest returns on purpose. The bridge and
host tests use it to check that a gadget is turned off after a trap in
any of its calls.

The calls that take an argument trap when it is `trap`: `search` (query),
`execute` (command), `handle-message` (method), `shortcut-pressed`
(shortcut id), `run-task` (task id) and `on-setting-changed` (key).
`on-setting-changed` with the key `trap_entries` makes the next
`entries()` trap. `handle-message` with the method `count` answers how
often `enable()` ran. Every other call is a no-op copy of the minimal
gadget.

## Rebuilding

Rebuilt by `just build-test-fixtures`. See `../minimal-gadget/README.md`
for when fixtures must be rebuilt and why the `.wasm` artifact is
committed.
