# Bounds Test Gadget Fixture

Test-only WASM gadget whose `search` export misuses the guest on a query
keyword, so the host tests can check each bound the host puts on a guest.

| Query | What the guest does |
|---|---|
| `loop` | computes forever without calling the host |
| `sleep-300ms` | sleeps 300 ms through WASI poll, then returns |
| `sleep` | sleeps 60 s through WASI poll |
| `sleep-loop` | sleeps 10 ms through WASI poll in an endless loop |
| `clip-loop` | writes 8 MiB to the clipboard in an endless loop, host calls that copy a lot and never wait |
| `grow` | allocates and touches 512 MiB |
| `grow-ok` | allocates and touches 8 MiB |
| `reserve-then-loop` | asks for 1 GiB with `try_reserve` (a refusal is survived), then computes forever |
| `bulk` | returns 1 500 result titles of 64 KiB each, 94 MiB lifted from 94 MiB of guest memory |
| `alias` | returns 1 000 000 result titles that all point at one 64 KiB buffer |
| `fill30` | returns one result whose title is 30 MiB |
| `clip2` | writes 30 MiB to the clipboard twice in one call |
| anything else | returns nothing |

`enable()` publishes one catalog entry titled `Bounded`, so a test can read
the published list while the lane runs a call that never ends.

A `setting-changed` event of `gadget-events.update` with the key
`loop_enable` makes the next `enable()` compute forever. An `action`
event with the command `loop` computes forever; one with `late` sleeps
3 s and then answers `show-message("done")`, `rerun-query` and
`open-settings`.

The probe `loop` (the action `loop\n<payload>`) computes forever. The
probe `clip-write` writes every format to the clipboard with both marks,
the payload as the path of the file, and answers the host's error. Every
other probe answers an empty string. The tests send them on the instance;
the call has a different time limit than `search`.

`alias` builds `String`s that share one allocation, so a guest that returns
the list without the host failing its lift would free the buffer a million
times. The host fails the lift first, which is what the test asserts.

## Rebuilding

Rebuilt by `just build-test-fixtures`. See `../minimal-gadget/README.md`
for when fixtures must be rebuilt and why the `.wasm` artifact is
committed.
