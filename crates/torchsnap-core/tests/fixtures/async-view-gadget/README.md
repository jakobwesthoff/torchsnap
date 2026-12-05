# async-view-gadget

Test fixture built on the gadget SDK: one view, `page`, whose tasks start
requests, so the host's tests can see what a session owns. A view message
is an action `{"<Name>":<argument>}`; the opening argument `fetch:<url>`
starts a fetch inside `open`, and `sleep:<ms>` starts a sleep there.

The view shows its `status` as a status line and two items, `s1` and
`s2`. A finished task's message changes the status.

Messages:

- `Fetch(url)`: a task `fetch` fetches the URL; the status becomes
  `http <status>` or `http error <error>`.
- `Sleep(ms)`: a task `sleep` sleeps; the status becomes `slept`.
- `Sleeps(n)`: `n` tasks start an hour-long sleep each; a refused start
  makes the status `sleep <i> rejected`.
- `SleepDismiss(ms)`, `FetchDismiss(url)`: the task ends in `dismiss`.
- `FetchOpenSettings(url)`: the task ends in `open-settings`.
- `FetchSelect(url, key)`: the task ends in `select` of the item `key`.
- `FetchSetQuery(url, text)`: the task ends in `set-query`.
- `FetchRetitle(url)`: the task retitles the item `s1` with the status.
- `FetchThenFetch(url)`: the message of the first fetch starts a second
  one to the same URL.
- `SelectFetches(url)`: from then on a selection the host reports starts a
  fetch of the URL.
- `Panic`: a task panics.

Messages that make tasks wake each other with no request in between (gates
open and close in the gadget's one thread):

- View `WaitForGate`: a task waits for gate A, then the status becomes
  `gate opened`. The gadget message `OpenGate` runs a task that opens it.
- View `Ping` and gadget `Pong`: the two bounce gates A and B for ever;
  gadget `Kick` opens gate A once to start it.
- View `HoldClose` and gadget `WaitForClose`: closing the view drops the
  view's task, which opens the gate the gadget's task waits for, whose
  message `Closed` answers `refresh-search`.
