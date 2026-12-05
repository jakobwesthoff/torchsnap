# requests-gadget

Test fixture that calls `requests.start-sleep` directly (no SDK), so a
test sees which exports the host lets start a request.

- `describe` tries to start a sleep every time it runs and records the
  answer as `describe: started` or `describe: <the host's error>`.
- The `stats` item `start` tries to start a sleep and answers the result
  as the row `start`. The item `log` answers what `describe` recorded, one
  row per line.
- A search for `go` starts a sleep and answers nothing.
