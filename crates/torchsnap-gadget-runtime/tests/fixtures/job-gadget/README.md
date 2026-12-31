# Job test gadget fixture

Test-only WASM gadget built on the gadget SDK's job helper (`jobs`). The
host tests start its job from outside and call the gadget's lane while the
job runs, to see how long such a call waits.

Settings actions:

- `start`: starts the job `fill`, which inserts numbers into `numbers`, one
  row for each unit of work, in chunks of the default slice of 100 ms with
  the default pause of 50 ms. It has more rows to write than a test waits
  for.
- `start-paused`: starts `fill` with 400 rows, at most 200 in a chunk, and a
  pause of an hour. The first chunk runs within the action, so a test finds
  the job between two chunks for as long as it likes.
- `start-hanging`: starts `fill` with the same 400 rows and the default
  pause. Its second chunk writes its rows and then never returns, so a test
  finds the job inside a chunk.
- `cancel`: asks the job to stop; its clean-up empties `numbers`.
- `ping`: does nothing. A test times it to see what a call waits for.

The job a new instance resumes has the default pause and does not hang, so
it runs to its end.

The job keeps its checkpoint and status in the SDK's table
`_torchsnap_jobs`, which the host tests read from a connection of their
own.

## Rebuilding

Rebuilt by `just build-test-fixtures`. See `../minimal-gadget/README.md`
for when fixtures must be rebuilt and why the `.wasm` artifact is
committed.
