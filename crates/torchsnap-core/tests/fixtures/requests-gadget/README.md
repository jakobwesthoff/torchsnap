# requests-gadget

Test fixture that calls `requests.start-sleep` directly (no SDK), so a
test sees which exports the host lets start a request.

- `describe` tries to start a sleep every time it runs and records the
  answer as `describe: started` or `describe: <the host's error>`.
- The `stats` item `start` tries to start a sleep and answers the result
  as the row `start`. The item `log` answers what `describe` recorded, one
  row per line.
- A search for `go` starts a sleep and answers nothing.
- A settings action answers effects by its name, as the guest gives them:
  `blank` a `show-message` of white space, `clear-problem` a
  `clear-problem`, `dismiss` a `dismiss`, `problem` a `report-problem`
  ("it broke"), `refresh` a `refresh-search` and `two-messages` two
  `show-message` effects.
