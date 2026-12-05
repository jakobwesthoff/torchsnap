# 109. Give the gadget API 0.11 its shape and the manifest ids and permissions

Date: 2026-11-24

## Status

Accepted

Amends [32. WASM plugin scheduled tasks](0032-wasm-plugin-scheduled-tasks.md) (`[schedules.<id>]` replaces `[[tasks]]`)

Amends [33. WASM plugin bridge owns instance lifecycle with compile at load and instantiate on enable](0033-wasm-plugin-bridge-owns-instance-lifecycle-with-compile-at-load-and-instantiate-on-enable.md) (`[schedules.<id>]`)

Amends [38. WASM plugin HTTP API](0038-wasm-plugin-http-api.md) (`max-body-bytes`, the records of `http`, `props`)

Amends [39. WASM plugin assets API](0039-wasm-plugin-assets-api.md) (`io`, `other`)

Amends [40. WASM plugin command API](0040-wasm-plugin-command-api.md) (`timed-out` gone, `output-incomplete`, `command-error` without `permission-denied`, `opener-error` without `backend-failure`)

Amends [45. App icon entry icon variant](0045-app-icon-entry-icon-variant.md) (the permission is `app-icons`)

Rewrites in place, as the gadget API of 0.11 has them: 77, 116, 117, 119, 120, 121, 122, 124 and 127.

## Context

The gadget API 0.10 had names and shapes that had to be settled before the first
declared 1.0: a `search` export that became the only entry of a query, request
parameters that could not grow, calls that waited on a request type shared by
three services, error types without a case for what no case names, and a
manifest whose permission names and ids followed no one rule. Both WIT packages
are at 0.11.0 and each minor refuses the previous minor's gadgets (ADR 100).

## Decision

**The query.** The export `search` is `query`. `query.describe` reports the
prefixes (`query-info`), and `query.answer` takes a `query-request` and returns
a `query-response`. `gadget-events.describe`, `gadget-info` and `stat-row` are
gone. `gadget-events.update`, `gadget-events.stats` and `ui.close` take request
records (`update-request`, `stats-request`, `close-info`). A settings `stats`
item answers with a `ts.facts` tree. A tree has no `root` field: its first node
is the root. A timer is `{ key, interval-ms, props }`. The effect `close` is
`close-view` and `refresh-search` is `rerun-query`.

**Effects and the catalog.** A call's effects travel as one list per command
(`list<list<effect>>`), and a command that holds an extension the host cannot
honour and that is not marked optional is dropped as a whole, with one
aggregated record per call. `catalog.publish` returns `publish-outcome` with
`accepted`, `cut`, `reason` and `props`.

**Requests by capability.** `requests` keeps `request-id`, `start-error`,
`start-sleep(duration-ms)` and `cancel`. `http` and `command` are interfaces
with their own records and a `start` and a `take` each, and
`website-metadata` has `start-fetch` and `take-fetch`. A gadget that imports
`http` without `[permissions.http]` origins, or `command` without a
`[[permissions.command]]` rule, is refused at load. A start the host refuses
says why with `start-error`: `permission-denied`, `invalid-argument`, `busy`,
`not-in-call` or `other`. In the Rust SDK `RequestError` is `Rejected`,
`Failed` or `Lost` and can grow, and no name ends in `_async`.

**Case names.** Every error variant of the host package ends in
`other(string)` (ADR 100). `clipboard-error` has `permission-denied` and
`other`, and `opener-error` has `invalid-path` for a relative path and no
`backend-failure`. `fs-error` has `not-downloaded`, `too-large` and
`not-a-file` besides its earlier cases, `assets-error.io-error` is `io`, and
`resolve-error` and `website-metadata-error` gain `other`.
`website-metadata-error` and `command-error` have no `permission-denied`: the
gate refuses the import of a gadget without the grant. A command result has
`output-incomplete` and no `timed-out`. SQL calls fail with `sql-error`
(`full`, `too-large`, `busy`, `constraint`, `invalid-statement`, `other`), and
`sql-storage.connection` returns it too, so a database that is not open is an
error and no trap. SQLite's limits on the shape of a statement are an
`invalid-statement`.

**Properties on host records.** The type-only interface `torchsnap:host/props`
has `prop`. `http-request`, `http-response`, `command-options`,
`command-result`, `file-metadata`, `cache-entry` and `frecency-item` end in
`props`. A host ignores a property it does not know and so does a gadget.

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

**The manifest.** Scheduled work is `[schedules.<id>]` with a `cron` key.
`[[tasks]]` is refused. A settings `stats` or `action` item has an `id`, unique
on the page. Schedule, shortcut and settings item ids and view names use
lowercase letters, digits and inner hyphens. `[storage.sql]` grants the
database by itself. `settings` and `frecency` need no permission. The
`icon-cache` permission is `app-icons`.

## Consequences

- Gadgets built for 0.10 must be rebuilt, and the bundled gadgets and the test
  fixtures were rebuilt with this change.
- The accepted breaks of each step are listed in
  `gadgets/released-api/accepted-breaks.toml`, with a reason each.
