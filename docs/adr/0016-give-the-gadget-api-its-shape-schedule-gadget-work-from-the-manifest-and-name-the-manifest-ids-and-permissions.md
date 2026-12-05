# 16. Give the gadget API its shape, schedule gadget work from the manifest and name the manifest ids and permissions

Date: 2026-04-08

## Status

Accepted

Amends [14. Embed the fonts and the Heroicons, resolve shipped files by name and let gadgets name icons the host resolves](0014-embed-the-fonts-and-the-heroicons-resolve-shipped-files-by-name-and-let-gadgets-name-icons-the-host-resolves.md)

Amends [20. Gate opener and HTTP calls by manifest allowlists and leave a gadget's own assets ungated](0020-gate-opener-and-http-calls-by-manifest-allowlists-and-leave-a-gadget-s-own-assets-ungated.md)

Amends [21. Run commands only as the manifest rules grant, bind them to what the install review shows and resolve the program at each call](0021-run-commands-only-as-the-manifest-rules-grant-bind-them-to-what-the-install-review-shows-and-resolve-the-program-at-each-call.md)

Amended by [17. Compile gadgets with Winch into a file-backed cache and instantiate them only while enabled](0017-compile-gadgets-with-winch-into-a-file-backed-cache-and-instantiate-them-only-while-enabled.md)

Amended by [47. Take search prefixes from gadget code and remove the 0.7 gadget interfaces](0047-take-search-prefixes-from-gadget-code-and-remove-the-0-7-gadget-interfaces.md)

Amended by [59. Send effects as one flat list and drop an unknown extension effect alone](0059-send-effects-as-one-flat-list-and-drop-an-unknown-extension-effect-alone.md)

Amended by [61. Run a gadget's periodic work from its timer subscriptions and remove the manifest schedules](0061-run-a-gadget-s-periodic-work-from-its-timer-subscriptions-and-remove-the-manifest-schedules.md)

## Context

The gadget API 0.10 had names and shapes that had to be settled before the first
declared 1.0: a `search` export that became the only entry of a query, request
parameters that could not grow, calls that waited on a request type shared by
three services, error types without a case for what no case names, and a
manifest whose permission names and ids followed no one rule. Both WIT packages
are at 0.12.0 and each minor refuses the previous minor's gadgets (ADR 26).

## Decision

**The query.** The export `search` is `query`. `query.describe` reports the
prefixes (`query-info`), and `query.answer` takes a `query-request` and returns
a `query-response`. `gadget-events.describe`, `gadget-info` and `stat-row` are
gone. `gadget-events.update`, `gadget-events.stats` and `ui.close` take request
records (`update-request`, `stats-request`); `ui.close` takes the session id
alone. A settings `stats` item answers with a `ts.facts` tree. A tree has no `root` field: its first node
is the root. A timer is `{ key, interval-ms }`. The effect `close` is
`close-view` and `refresh-search` is `rerun-query`.

**Effects and the catalog.** A call's effects travel as one list per command
(`list<list<effect>>`), and a command that holds an extension the host cannot
honour and that is not marked optional is dropped as a whole, with one
aggregated record per call. `catalog.publish` returns `publish-outcome` with
`accepted`, `cut` and `reason`.

**Requests by capability.** `requests` keeps `request-id`, `start-error`,
`start-sleep(duration-ms)` and `cancel`. `http` and `command` are interfaces
with their own records and a `start` and a `take` each, and
`website-metadata` has `start-fetch` and `take-fetch`. A gadget that imports
`http` without `[permissions.http]` origins, or `command` without a
`[[permissions.command]]` rule, is refused at load. A start the host refuses
says why with `start-error`: `denied`, `invalid-argument`, `busy`,
`not-in-call` or `other`. In the Rust SDK `RequestError` is `Rejected`,
`Failed` or `Lost` and can grow, and no name ends in `_async`.

**Case names.** Every error variant of the host package ends in
`other(string)` (ADR 26). `clipboard-error` has `denied` and
`other`, and `opener-error` has `invalid-path` for a relative path and no
`backend-failure`. `fs-error` has `not-downloaded`, `too-large` and
`not-a-file` besides its earlier cases, `assets-error.io-error` is `io`, and
`resolve-error` and `website-metadata-error` gain `other`.
`website-metadata-error` and `command-error` have no `denied`: the
gate refuses the import of a gadget without the grant. A command result has
`output-incomplete` and no `timed-out`. SQL calls fail with `sql-error`
(`full`, `too-large`, `busy`, `constraint`, `invalid-statement`, `other`), and
`sql-storage.connection` returns it too, so a database that is not open is an
error and no trap. SQLite's limits on the shape of a statement are an
`invalid-statement`.

**No property lists before 1.0.** No record ends in `props: list<prop>`, and
the types `prop` and `value` and the host interface `props` are gone. The
items on screen of a collection are `collection-state.visible`, an
`item-range` of `start` and `count`, and the image keys the host dropped are
`host-state.images-missing`. The arguments of an `extension` are
`extension-arg` records with an `extension-value`.

**Units and verbs.** Names carry their unit: `duration-ms`, `interval-ms`,
`max-body-bytes`, `size-bytes`, `duration-us`. The filesystem calls are `read`,
`exists` and `metadata`. A frecency item has a `key`.

**Frecency by view.** `frecency.top-items(view, limit)` reads the result
list's items with `none` and one view's with `some(name)`. The host stores a
view item as `view:<view>:<key>`, so the prefix `view:` is reserved: the host
does not record a result row whose key starts with it.

**The SDK.** Each capability is a module of the Rust SDK with its own types:
the error types, the enums and the records of the responses and results can
grow, the generated bindings are `#[doc(hidden)]`, and a test of the SDK fails
for a public item that names a generated type.

**Scheduled work.** WASM gadgets have no threads, so the host runs their
schedules. A gadget declares each as `[schedules.<id>]` with a `cron` key, a
5-field POSIX expression `minute hour day month weekday`, and `[[tasks]]` is
refused. The manifest parse validates every expression and id, so a broken
schedule fails the gadget's load. A 6 or 7 field expression is refused: there
is no sub-minute scheduling. The bridge runs one scheduler loop per running
gadget, spawned only when the manifest declares a schedule. It sleeps until
the earliest next fire across all the gadget's schedules and queues the event
`scheduled(id)` for `gadget-events.update`. It asks `cron` for the next fire
again after every wake, so a clock jump, a sleep of the machine and a change
of daylight saving time follow the iterator of `cron`. The first fire is the
next match: nothing fires on enable, and fires missed while the app was closed
are not made up. The scheduler stops when the gadget stops.

**The manifest.** A settings `stats` or `action` item has an `id`, unique
on the page. Schedule, shortcut and settings item ids and view names use
lowercase letters, digits and inner hyphens. `[storage.sql]` grants the
database by itself. `settings` and `frecency` need no permission. The
`icon-cache` permission is `app-icons`.

## Consequences

- Gadgets built for 0.10 must be rebuilt, and the bundled gadgets and the test
  fixtures were rebuilt with this change.
- A new minor before 1.0 needs no accepted breaks (ADR 26).
