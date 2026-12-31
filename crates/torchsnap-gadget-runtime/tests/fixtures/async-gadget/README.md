# async-gadget

Test fixture built on the gadget SDK. An action is `{"Do":"<mode>"}`; a
task's message comes back as `{"Done":"<text>"}`. What happened is kept in
a log that the `log` stats item answers, one row per line.

Modes:

- `sleep-dismiss`: sleeps 100 ms in a task, then answers `dismiss`.
- `sleep-refresh`: sleeps 100 ms in a task, then answers `rerun_query`.
- `sleep-long`: a task under the key `long` sleeps an hour.
- `cancel-long`: cancels the task under the key `long`.
- `sleeps:<n>`: `n` tasks each start an hour-long sleep; a refused start is
  logged as `sleep <i> rejected`.
- `http:<url>`: fetches the URL, logs the status or the error.
- `http-twice:<url>`: fetches the URL twice in a row inside one task.
- `http-dismiss:<url>`: fetches the URL, logs `fetched <result>` and answers
  `dismiss`.
- `sleep-then-http:<url>`: sleeps 100 ms, then fetches the URL.
- `command:<binary>`: runs the binary with the argument `hi`, logs the
  exit code or the error.
- `metadata:<domain>`: looks the domain up, logs the answer or the error.
- `refused-then-task`: a task starts a command that no rule accepts; its
  message starts a second task that sleeps an hour.
- `problem`, `refresh`: answer `report_problem` and `rerun_query`.
- `timers:<n>`: from now on the gadget subscribes to `n` timers `t0` to
  `t<n-1>` of one hour; each tick is logged.
- At start the gadget runs a task `boot` whose message `booted` answers `rerun_query`. Its prefix is `as:`.
- With the setting `nap-at-start` turned on, it also begins `sleep-refresh` at start.
- A search for `spin` starts a task that needs 100 polls, which is more rounds
  than one call runs; the search asks to be called again and the task logs
  `spun` in a later call.
- `fast-timer:<ms>`: subscribes to a timer `fast` of that period; each tick
  answers `rerun_query`.

A setting change, a shortcut press and a settings action are each logged
as `setting <key>=<json>`, `shortcut <id>` and `settings action <item>`. The settings action `fails`
answers a `show-message` effect with the text `the action failed`.
