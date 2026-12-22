# Search Pipeline

End-to-end flow of a single keystroke from the launcher input through the
host, into gadgets, and back up to the launcher window as streaming
batches.

## Launcher entry

The launcher window (`crates/torchsnap-app/src/windows/launcher/mod.rs`,
`start_search`) calls `LauncherPort::search(query, sink)`. Each query
change starts a new search. Until the new search's first message
arrives, the rows of the previous query stay on screen. The first
message then replaces them, and an empty query clears them at once.

`CoreLauncher::search` (`crates/torchsnap-app/src/adapters/launcher.rs`)
runs `GadgetHost::search(&query, &forward)` on the runtime. `forward`
is the `ResultSink` of the core (`crates/torchsnap-gadget-services/src/host_api/sinks.rs`):
once the returned `SearchHandle` is dropped, it answers `SinkClosed`,
which tells the host to stop sending. Tasks that already run continue.

Message shape: `crates/torchsnap-gadget-services/src/host_api/commands/types.rs`. Variants
are `SearchResults { source, entries, matchedPrefix }`,
`Inline(Option<InlineView>)`, `Note { gadget, text }`,
`Refreshed { source, entries }` and `Done`. `source` is
`ResultSource::Catalog` or `ResultSource::Gadget { id }`. The adapter
turns a `SearchResults` message into `SearchMessage::Results { source,
entries }` of the launcher port, names the catalog source `"catalog"`
and does not forward the matched prefix. `Inline` becomes the port's
`SearchMessage::Inline` (`convert_inline` copies the offer into the
launcher's own `InlineView`), `Note` the port's `Note`,
`Refreshed` `SearchMessage::Refreshed { source, entries }` and `Done`
`SearchMessage::Done`.

The launcher keeps one batch per source. A new batch replaces the batch
of its source, and an empty batch removes the source
(`ResultSet::apply_batch`, `windows/launcher/results.rs`). All batches
are merged and sorted with `compare_entries` (see
[Sort comparator](#sort-comparator)).

`GadgetHost::execute(entry, slot, stamp, services)` runs the
action in `slot` of an entry. Its doc requires callers to invoke it
from a thread with a current Tokio runtime.

## Host dispatch: `GadgetHost::search`

`crates/torchsnap-gadget-host/src/lib.rs`

Two branches: prefix-exclusive and the normal catalog + fan-out path.
Empty queries short-circuit by sending only `Done`.

`search` in this document is the host's own trait method
(`ErasedSearch::search`). For a WASM gadget the bridge forwards it to the
`query.answer` export.

### Prefix-exclusive routing (ADR 0008)

`find_prefix_match` walks the prefixes of the active gadget slots, as
`Gadget::search_prefixes()` (`crates/torchsnap-gadget-services/src/host_api/gadget_contract.rs`)
reports them, with one
owner per prefix. `prefix_owners` picks the owner when two active
gadgets claim the same prefix: a gadget that ships with the app
(`Builtin` or `System`, or a `Dev` gadget that `gadgets/bundled.toml`
lists, `GadgetSourceKind::ships_with_app`) wins, else the one that
started first, else
the earlier slot; the other keeps its other prefixes (ADR 0044). The
longest prefix that is a literal `starts_with` match wins; ties are not
possible because length is the sole key and disabled slots are skipped.

When a prefix matches:

1. The matched prefix is stripped from the query.
2. The gadget's `search(stripped, Some(prefix))` runs on a single
   `tokio::task::spawn_blocking`. The search holds the gadget's
   refresh back until its batch is sent (`RefreshHub::keystroke`).
3. The inline answer is taken out of the returned `GadgetResponse`
   (`take_inline`), and `process_gadget_response` turns its rows into
   `SourcedEntry` values.
4. Frecency bonuses are applied to the entries, then a stable
   score-DESC sort is used (not the full `cmp_sort_key`) so the
   gadget's intended ordering for equal-score items is preserved.
5. One `SearchResults` message is emitted with `matched_prefix:
   Some(prefix)`, then the inline answer goes to the inline pool (see
   [Inline view](#inline-view)), and `Done` follows.

No catalog search runs. No other gadget runs. This is the "exclusive"
in ADR 0008's exclusive routing.

### Normal path: catalog + concurrent query gadgets (ADR 0008)

When no prefix matches, every active gadget participates regardless of
whether it also declares prefixes (ADR 0008).

#### Phase 1: catalog (synchronous, single batch)

`search_catalogs_static` in `crates/torchsnap-gadget-host/src/lib.rs`.

The host clones an `Arc<dyn Gadget>` for every active slot and offloads
to `spawn_blocking`. Inside the blocking task:

- One `ui::Matcher` (`gadgets/gadget-ui/src/matcher.rs`) is built for
  the query, the matcher a gadget ranks its own rows with, so the
  catalog's scores and a gadget's sort together.
- For each gadget, `entries()` is called. It returns a shared slice
  (`Arc<[CatalogEntry]>`): a native gadget's list, a WASM gadget's the
  list it published last (ADR 0046), read without a call into the
  guest. The app launcher keeps its list encoded and hands out the same
  slice until a discovery replaces it.
- Each entry's title is cleaned as the row draws it; a plain title is
  borrowed as it is. `Matcher::score` scores the title and each keyword
  on its own and takes the best, a keyword one point below the same
  match on the title, so a title match wins a tie. When none holds every
  word of the query, the texts joined by spaces score once more.
- A match produces a `SourcedEntry` whose `title_positions` are
  `Matcher::highlights` of the cleaned title (empty when only keywords
  match), and an empty `subtitle_positions`.
- `FrecencyStore::apply_scores` adds per-source bonuses to the slice
  this gadget contributed.
- The full vector is sorted by `SourcedEntry::cmp_sort_key`: score
  DESC, source ASC, id ASC.

The host always emits exactly one `SearchResults { source: Catalog,
... }` message even when the vector is empty. The launcher replaces the
catalog's earlier batch with it, so an empty batch removes the catalog's
old rows.

#### Phase 2: query-gadget fan-out

Every active slot is dispatched in parallel via a `tokio::task::JoinSet`
of `spawn_blocking` tasks. Each task calls `gadget.search(query, None)`
(no `matched_prefix` because prefix routing already exclusive-shorted)
and yields `(source, response)`.

The host drains the `JoinSet` with `join_next().await`. Order of
arrival is non-deterministic. Per response:

- `None` → skip (catalog-only or query-but-not-relevant gadgets).
- `Some(response)` → the inline answer is taken out and goes to the
  inline pool. When the response has a rows list (`sends_a_batch`), its
  rows get the frecency bonus, are sorted by `cmp_sort_key` and go out
  as `SearchResults`; a response without one, such as a gadget that
  answered with an inline view only, sends no batch.

An empty entry list is still emitted so the launcher removes that
source's earlier rows.

After the `JoinSet` drains, the host emits `Done`.

### Concurrency model

- Catalog phase: one `spawn_blocking` task. Blocks Phase 2 from
  starting because the await is sequential.
- Query phase: N concurrent `spawn_blocking` tasks (one per active
  gadget) on Tokio's blocking pool. The host streams results back as
  each task completes, with no all-or-nothing barrier.
- A WASM gadget whose guest call has held the store for more than 500 ms,
  or whose start still runs, is skipped: `WasmGadgetBridge::search`
  answers `None` without calling the guest (`BusyTimes::skip_search` in
  `crates/torchsnap-gadget-runtime/src/bridge.rs`, ADR 0044). The skip is owed: when that call or the
  start ends, the bridge raises a `rerun-query` for the gadget
  (`owe_search`). Its catalog still matches, since `entries()` reads the
  published list without a call.

### Stale-call elision (WASM only)

`crates/torchsnap-gadget-runtime/src/runtime/instance.rs`.

WASM components are single-threaded by spec, so every guest export
serializes on the per-instance store mutex. When a guest call runs
long, every later keystroke's search queues behind it. Without elision,
FIFO would drain the entire backlog after the slow call finishes,
wasting compute on results of queries the user has already replaced.

Each `query.answer` call carries the host's order of it, a
`SearchOrder::Host { generation, sequence }` (`entry_store.rs`): the
generation of the search and the sequence of the call inside it, the
keystroke's own search before its reruns. `WasmGadgetInstance::search`
records the order in `newest_search` when it is the newest, and compares
again *after* acquiring the store lock. A call that is older in host
order than one recorded does not run, and its answer is `None`: the
gadget was not asked, so its rows and its inline view stay as they are.
The order is the host's, not the order in which calls reach the
instance, so a stale call that arrives late is the one skipped. A call
with `SearchOrder::Latest`, such as a test's, is neither recorded nor
skipped.

A component without the `query` export answers every call with an empty
answer, which offers nothing and takes nothing back.

Native gadgets do not have this problem and do not need this gate.

## `process_gadget_response`

`crates/torchsnap-gadget-host/src/lib.rs`.

Turns the rows of a `GadgetResponse` (host-internal, in
`commands/types.rs`) into `SourcedEntry` values with
`SourcedEntry::new(source, ...)`: the list of `Results(list)`, or the
`results` of `WithInline { inline, results }`, none when `results` is
`None`. The inline answer is taken out before (`take_inline`).

## Inline view

Every gadget of a search may offer one inline view (ADR 0035). The host
keeps the latest offer of each gadget in an `InlinePool`
(`crates/torchsnap-gadget-services/src/host_api/inline_pool.rs`) and picks the winner: the
highest score (0 to 1 000), a tie to a bundled gadget, then to the lower
gadget id. `update_inline` takes in each answer, `None` taking an offer
back, and sends `SearchMessage::Inline` when the winner changes; a
refused view becomes a `SearchMessage::Note` (at most once every two
seconds per gadget, `crates/torchsnap-gadget-runtime/src/gadget_notes.rs`). Each winner gets a new serial,
and the entry store keeps its actions under `(owner, key, serial)`
(`insert_inline`). Once every gadget of the fan-out that may offer an
inline view (`Gadget::may_offer_inline`, for a WASM gadget its
`inline-view` permission) has answered and no inline message went out,
`finish_inline` sends `Inline(None)`; with no such gadget, right after the
catalog batch, and on the prefix path after its one gadget. Messages go
out under the inline
lock, so the winners of a refresh and of the fan-out reach the launcher
in the order the host picked them.

A gadget that stops running (turned off, crashed, or a start that a
search reached failed) takes its offer back: the slot's `note_start`
asks the `RefreshHub` to `withdraw` it, and `withdraw_inline` takes the
offer out of the pool of the search on screen. When the offer was the
winner, the launcher gets the next winner, marked as refreshed, or
`Inline(None)` when no offer is left. An offer of a gadget that is no longer active counts
as none, so an answer still under way when the gadget stopped cannot
bring it back. The view leaves once the gadget's `disable()` returned,
which waits only while a call of the gadget still runs.

## Rerun (ADR 0044)

`crates/torchsnap-gadget-host/src/search_refresh.rs` holds `RefreshHub`, which remembers the search on
screen. A gadget that answers a call with `rerun-query` asks the hub
(`refresh.ask`) to run its query again with the arguments of its last
keystroke batch. A gadget reruns at most once per 250 ms
(`REFRESH_WINDOW`), an ask inside that window runs at its end, and later
asks fold into it. A rerun waits while that gadget answers a keystroke
(the `RefreshHub::keystroke` hold of both search paths) and is dropped
when a newer search began, the gadget is off or the search ended. Its
answer goes through the active search's sink as
`SearchMessage::Refreshed`, which replaces that gadget's rows in the
launcher, and its inline answer goes to the inline pool like a
keystroke's, marked as refreshed. A rerun carries no stamp, and the host
acts on no effect of it.

When a rerun changes the selected row or the selected inline view,
the launcher drops an Enter or slot key within 400 ms (`CHANGE_DELAY`) and
its footer says "Changed, press again".

## Sort comparator

The host sorts each batch before it sends it:

- Catalog phase and fan-out phase: `(score DESC, source ASC, id ASC)`,
  `SourcedEntry::cmp_sort_key` in `commands/types.rs`.
- Prefix phase: score DESC only, with a stable sort, so rows of equal
  score keep the order the gadget answered in. The frecency bonus is
  part of the score before the sort.

When a batch arrives, the launcher (`ResultSet::apply_batch`,
`crates/torchsnap-app/src/windows/launcher/results.rs`) gives it a batch
number, counting up per search, and each row its index in the batch. A
batch that replaces its source, such as a `Refreshed` one, keeps the
number of the batch it replaces; a source that was removed by an empty
batch and sends rows again gets a new number. `compare_entries` sorts
the merged rows by `(score DESC, source ASC, batch number ASC, index
ASC)`. No two rows share a batch number and an index, so the order is
total, and rows of equal score and gadget keep the host's order.

Without a prefix this gives the host's order, with one difference: a
catalog row and a query row of the same gadget with equal scores go by
batch, not by entry id, so the catalog row comes first. Behind a prefix
the gadget's order of equal-score rows reaches the screen.

The selection the user moved stays on its row across a batch:
`ListState::keep_entry_after_merge` finds the row again by its gadget
and id.

## EntryStore: search-to-execute handoff

`EntryStore` (`crates/torchsnap-gadget-services/src/host_api/entry_store.rs`) bridges the gap between
the search phase and the execute phase. It holds the `ScoredEntry`
values of the most recent search, keyed by
`EntryRef` (the gadget's id and the item id), together with the current search
generation, both under one `RwLock`.

- **During search**, `entry_store.begin_search()` runs at the top of
  every `GadgetHost::search` invocation, empty queries included. It clears the entries and
  returns a new `SearchGeneration`. As each batch of results (catalog
  or per-query-gadget) is produced, the entries are inserted together
  with that generation. Every keystroke starts a new search without
  cancelling the previous one, so an older search can still deliver
  results. The store drops inserts from any generation but the
  current one.
- **During execute**, `GadgetHost::execute(entry, slot)`
  looks up the entry with `entry_store.get(entry)` and
  takes the command of the action in `slot`
  (`resolve_command` in `crates/torchsnap-gadget-host/src/lib.rs`). That command goes to the
  gadget's `execute_stamped()`, which for a WASM gadget sends it as
  the `action` event of `gadget-events.update`. The commands stay on
  the host side: the launcher receives each action as
  `{ slot, label }` only. If the entry is absent (stale UI referencing
  a previous search) or the slot is empty, the host logs the mismatch
  and returns no effects, so the launcher stays open.

See [02-data-types.md](02-data-types.md#execution) for the full
execute type contract.

## Frecency

Frecency is a host service. Each gadget slot has a scoped
`GadgetFrecency` handle. After a gadget's results are scored, the host
calls `FrecencyStore::apply_scores(source, &mut entries)` to add per-id
bonuses to that gadget's slice. Gadgets do nothing.

Recording happens on the *execute* side: `GadgetHost::execute` records
the use (`resolve_and_record_use`) *before* dispatching to the
gadget, so user intent is captured even when the action errors.

The WIT `frecency` interface (`gadgets/gadget-sdk/wit/deps/host/host.wit`)
is purely read-side: `top-items(view, limit)` lets a gadget read the top
items of its result list (`none`) or of one of its views (`some(name)`)
to drive UI like the emoji picker's empty-query browse mode. It is not
involved in the search-result-bonus path.

## Gadget contract

The host holds every gadget as `Arc<dyn Gadget>`
(`crates/torchsnap-gadget-services/src/host_api/gadget_contract.rs`). `Gadget` has the supertrait `ErasedSearch`, in
which action commands are opaque `String`s. The search-relevant
entry points:

- `Gadget::id() -> &str`: the `source` field on every emitted entry.
- `Gadget::search_prefixes() -> Arc<[String]>`: empty by default.
- `ErasedSearch::entries() -> Vec<CatalogEntry>`: empty by default
  (query-only gadgets); for a WASM gadget the published catalog.
- `ErasedSearch::search(query, matched_prefix) ->
  Option<GadgetResponse>`: `None` by default (catalog-only gadgets).
  `matched_prefix.is_some()` iff this is the prefix-exclusive path.
- `ErasedSearch::execute(&self, command: &str) ->
  anyhow::Result<NativeOutcome>`: runs the command of the triggered
  action. `execute_stamped` passes the key press's `UserStamp` along;
  the default ignores it.

Native gadgets implement `Gadget` and the typed `Search` trait, which
has the same three methods over the gadget's own
`type Command: Serialize + DeserializeOwned`. A blanket impl provides
`ErasedSearch` for every `Search` type. It encodes each command to
JSON, drops and logs an entry whose command does not encode, and
decodes the command string again before `Search::execute`.

WASM gadgets implement the WIT `query` and `gadget-events` interfaces
(`gadgets/gadget-sdk/wit/torchsnap-gadget.wit`) and reach the host through
`WasmGadgetBridge` (`crates/torchsnap-gadget-runtime/src/bridge.rs`), which implements `Gadget` and
`ErasedSearch` directly and passes command strings through unchanged.
The bridge's `search_prefixes()` returns the prefixes the gadget
described when it started (`query.describe`, kept in the bridge's slot),
none for a component without `query`, so prefix matching does not touch
the WASM store mutex.

WIT differences worth noting:

- WIT `query-response` is a record of an optional rows tree, an
  optional inline tree, a `wake-gadget` flag and properties (see
  [02-data-types.md](02-data-types.md#query-mode)). No rows tree
  and no inline view map to `Gadget::search` returning `None` for a
  gadget without the `inline-view` permission. An empty rows tree is
  distinct: it means "I am participating but have no entries", and is
  forwarded so per-source eviction works. A `wake-gadget` flag also
  asks the lane for another `gadget-events.update` call.
- An item carries `title_highlights` and `subtitle_highlights` as
  UTF-16 offsets, which match the host's `Utf16Positions`.
- An item and an inline view carry their actions in an `actions` object,
  one `{command, label, destructive}` object per slot. Each command string round-trips
  unchanged to the gadget's `action` event.

## Sample gadget shapes

- `gadgets/com-example-template/`: the one gadget with a search prefix (`tpl:`,
  `Gadget::PREFIXES`), a catalog entry and a settings page.
- `gadgets/app-torchsnap-bangs/`: query gadget without a prefix. It detects
  `!`-prefixed bang tokens anywhere in the query text.
- `gadgets/app-torchsnap-calculator/`: no search prefix. A math expression typed
  without a prefix that evaluates is answered with an inline view of its
  value, and anything else with nothing. `=` is the prefix of its
  calculator view, which lists the history.
- `gadgets/app-torchsnap-emoji-picker/`: no search prefix and no catalog entries. `:`
  is the prefix of its picker view, which uses `frecency::top-items` for
  an empty-query browse mode.
- `gadgets/app-torchsnap-hello-world/`: one catalog entry (`"greet"`), a query that
  ranks 50 000 generated petnames without a prefix, and an echo view
  behind `!`.

## Cancellation semantics

Dropping the `SearchHandle` of a superseded search makes its sink
answer `SinkClosed`. The host stops sending on it and ignores the error
(`let _ = on_results.send(...)`). Tasks already running on the blocking
pool are not cancelled. They run to completion and their messages are
discarded by the closed sink, and the `EntryStore` drops entries of any
generation but the current one. The WASM stale-elision path is the only
place that actively avoids redundant work.
