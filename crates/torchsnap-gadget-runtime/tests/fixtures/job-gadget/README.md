# Job test gadget fixture

Test-only WASM gadget built on the gadget SDK's job helper (`jobs`). The
host tests start its job from outside and call the gadget's lane while the
job runs, to see how long such a call waits.

Settings actions:

- `start`: starts the job `fill`, which inserts the numbers 0 to 59,999
  into `numbers`, one row for each unit of work, in chunks of the default
  slice of 100 ms with the default pause of 50 ms.
- `cancel`: asks the job to stop; its clean-up empties `numbers`.
- `ping`: does nothing. A test times it to see what a call waits for.

The job keeps its checkpoint and status in the SDK's table
`_torchsnap_jobs`, which the host tests read from a connection of their
own.

## Rebuilding

Rebuilt by `just build-test-fixtures`. See `../minimal-gadget/README.md`
for when fixtures must be rebuilt and why the `.wasm` artifact is
committed.
