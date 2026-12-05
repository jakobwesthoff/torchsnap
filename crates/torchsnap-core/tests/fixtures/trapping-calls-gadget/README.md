# Trapping-Calls Test Gadget Fixture

Test-only WASM gadget whose guest exports panic on demand. A panic in a
wasm guest executes an `unreachable` instruction, so the host gets a
trap, not the `Err` string a guest returns on purpose. The bridge and
host tests use it to check that a gadget is turned off after a trap in
any of its calls.

A call traps when its argument is `trap`: `search` (query), the events
of `gadget-events.update` `action` (command), `shortcut` (shortcut id),
`scheduled` (task id) and `setting-changed` (key), and `handle-message`
(method), which the tests call on the instance. A `setting-changed`
event with the key `trap_entries` makes the next `entries()` trap.
`handle-message` with the method `count` answers how often `enable()`
ran. Every other call is a no-op copy of the minimal gadget.

## Rebuilding

Rebuilt by `just build-test-fixtures`. See `../minimal-gadget/README.md`
for when fixtures must be rebuilt and why the `.wasm` artifact is
committed.
