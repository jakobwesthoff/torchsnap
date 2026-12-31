# 16. Give the gadget API its shape and name the manifest ids and permissions

Date: 2026-04-08

## Status

Accepted

Amends [14. Embed the fonts and the Heroicons, resolve shipped files by name and let gadgets name icons the host resolves](0014-embed-the-fonts-and-the-heroicons-resolve-shipped-files-by-name-and-let-gadgets-name-icons-the-host-resolves.md)

Amends [20. Gate opener and HTTP calls by manifest allowlists and leave a gadget's own assets ungated](0020-gate-opener-and-http-calls-by-manifest-allowlists-and-leave-a-gadget-s-own-assets-ungated.md)

Amends [21. Run commands only as the manifest rules grant, bind them to what the install review shows and resolve the program at each call](0021-run-commands-only-as-the-manifest-rules-grant-bind-them-to-what-the-install-review-shows-and-resolve-the-program-at-each-call.md)

Amends [26. Version the gadget API in lockstep, declare it in the manifest and evolve the interfaces additively in two packages](0026-version-the-gadget-api-in-lockstep-declare-it-in-the-manifest-and-evolve-the-interfaces-additively-in-two-packages.md)

Amended by [17. Compile gadgets with Cranelift into a file-backed cache and instantiate them only while enabled](0017-compile-gadgets-with-cranelift-into-a-file-backed-cache-and-instantiate-them-only-while-enabled.md): a gadget's component is compiled into a cache file, and each time the gadget is turned on it gets a fresh instance.

Amended by [47. Take search prefixes from gadget code and remove the 0.7 gadget interfaces](0047-take-search-prefixes-from-gadget-code-and-remove-the-0-7-gadget-interfaces.md): a gadget's prefixes come from its code, `[query] root = false` takes it out of searches without a prefix, and the old interfaces are gone.

Amended by [56. Run a gadget's periodic work from its timer subscriptions on one service that spreads all recurring work over the wall clock](0056-run-a-gadget-s-periodic-work-from-its-timer-subscriptions-on-one-service-that-spreads-all-recurring-work-over-the-wall-clock.md): a timer has a `placement`, so its ticks are spread over the wall clock unless it asks for exact ones.

Amended by [75. Watch and write the clipboard of macOS and Linux through one platform service](0075-watch-and-write-the-clipboard-of-macos-and-linux-through-one-platform-service.md): `clipboard.write` takes several formats and marks, in place of `write-text`.

## Context

The gadget API 0.10 had names and shapes that had to be settled before the first
declared 1.0: a `search` export that became the only entry of a query, request
parameters that could not grow, calls that waited on a request type shared by
three services, error types without a case for what no case names, and a
manifest whose permission names and ids followed no one rule. Both WIT packages
refuse a gadget built against another minor before 1.0 (ADR 26).

## Decision

**The query.** The export `search` is `query`. `query.describe` reports the
prefixes (`query-info`), and `query.answer` takes a `query-request` and returns
a `query-response`. `gadget-events.describe`, `gadget-info` and `stat-row` are
gone. `gadget-events.update`, `gadget-events.stats` and `ui.close` take request
records (`update-request`, `stats-request`); `ui.close` takes the session id
alone. A settings `stats` item answers with a `ts.facts` tree. A tree has no `root` field: its first node
is the root. A timer is `{ key, interval-ms }`. The effect `close` is
`close-view` and `refresh-search` is `rerun-query`.

**Effects and the catalog.** Both answers that carry effects,
`view-update` and `gadget-update`, hold `effects: list<effect>`, one flat
list. In the SDK `Cmd` holds a flat `Vec<Effect>`, and `Cmd::batch` appends
the effects of its commands in order. The `extension` case stays in the WIT
variants as the place where effects grow after 1.0 (ADR 26). The host knows
no extension kind and drops each `extension` effect on its own, keeping the
other effects of the answer. One call writes one warn record on the target
`gadget.effect` with the count of dropped effects and the first kind, cut to
64 bytes. An `optional` flag in an extension's args has no meaning.
The SDK's test harness drops an extension the same way and writes a warn
record per effect. The SDK keeps its private extension kinds for a view's
messages to its gadget (`torchsnap.sdk.to-gadget` and its reply) and takes
them out of the flat list before the effects cross WIT. `catalog.publish`
returns `publish-outcome` with `accepted` and `reason`.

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

**Periodic work.** The manifest has no `[schedules]` table and no
`[[tasks]]`. A gadget does periodic work with a timer subscription (ADR 56).

**The manifest.** A settings `stats` or `action` item has an `id`, unique
on the page. Shortcut and settings item ids and view names use
lowercase letters, digits and inner hyphens. `[storage.sql]` grants the
database by itself. `settings` and `frecency` need no permission. The
`icon-cache` permission is `app-icons`.

## Consequences

- Gadgets built for 0.10 must be rebuilt, and the bundled gadgets and the test
  fixtures were rebuilt with this change.
- A new minor before 1.0 needs no accepted breaks (ADR 26).
