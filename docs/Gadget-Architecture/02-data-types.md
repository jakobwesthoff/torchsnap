# Gadget Data Types

The canonical names live in the WIT of `gadgets/gadget-sdk/wit/`:
`torchsnap-gadget.wit` (package `torchsnap:gadget`) and
`deps/host/host.wit` (package `torchsnap:host`). Where the Rust host
keeps a parallel definition (richer or differently shaped), it lives
in `crates/torchsnap-host-api/src/commands/types.rs`. The model types the
host and the SDK share without a WIT boundary in between (`Effect`,
`ViewRequest`, `Cmd`, `Sub`, `Icon`, `Actions`, the wire tree and its
validator) live in the crate `gadgets/gadget-ui/`. The
launcher window has its own copies in
`crates/torchsnap-app/src/ports/launcher.rs`; the adapter in
`crates/torchsnap-app/src/adapters/launcher.rs` converts between them.

This document covers the types gadgets exchange with the host:
trees of rows, catalog entries and inline views, actions, icons,
effects, the events of `gadget-events`, and ancillary settings shapes.

## Where the types live

| Concept | WIT (guest-visible) | Host Rust |
|---|---|---|
| Tree | `tree.tree`, `tree.node` | `WireTree`, `WireNode` (`torchsnap-gadget-ui`, `wire.rs`) |
| Property list | `tree.prop`, `tree.value` | `Prop`, `Value` (`torchsnap-gadget-ui`) |
| Answer to a query | `query.query-response` | `Option<GadgetResponse>` |
| Rows of a query answer | a `ts.results` tree of `ts.item` nodes in `query-response.results` | `ScoredEntry` |
| Inline view | a `ts.inline` tree in `query-response.inline` | `InlineOffer`, `InlineAnswer` |
| Catalog | a `ts.results` tree passed to `catalog.publish`, which answers with a `publish-outcome` | `CatalogEntry` in `PublishedCatalog` (`wasm/published_catalog.rs`) |
| Action, action slots | the `action.<slot>.label` and `action.<slot>.command` properties of `ts.item` and `ts.inline` | `Action<C>`, `EntryActions<C>`, `Slot` |
| Icon | the `icon-kind` and `icon` properties | `EntryIcon` |
| Effect | `ui-types.effect`, one list of effects per command | `Effect` (`torchsnap-gadget-ui`) |
| Subscription | `ui-types.subscription` | read by `TimerSet` (`wasm/timer_set.rs`) |
| Event to a gadget | `gadget-events.gadget-event`, in an `update-request` | `Event` of the lane (`wasm/runtime/lane.rs`) |
| A gadget's answer to events | `gadget-events.gadget-update` | `GadgetUpdate` (generated bindings) |
| Rows of a stats item | a `ts.facts` tree, the answer of `gadget-events.stats` | `StatLine` (`convert_stats` in `wasm/ui_tree.rs`) |

## Trees (`tree` interface)

Rows, a catalog, an inline view and the rows of a stats item cross the
boundary as trees (ADR 0114, ADR 0120). A tree is a flat table:

```wit
record node {
  kind: string,            // a kind of the host's vocabulary, such as "ts.item"
  key: option<string>,     // identity among its siblings
  props: list<prop>,
  children: list<u32>,     // indexes into the node table
}

record tree {
  nodes: list<node>,       // each node referenced at most once, only from a lower index; the root is index 0
  props: list<prop>,
}
```

A `prop` is a `name` and a `value` (`text`, `int`, `float`, `flag`,
`nodes`, `texts`, `ints`, `floats`, `data`). The kinds and properties
the host knows are listed in `gadgets/gadget-ui-host/vocabulary.json`, at
level 1, and `gadgets/gadget-ui-host/vocabulary-levels.md` shows each kind
with where it may stand; a test keeps the file equal to `vocabulary.rs`.
The model crate's validator checks every tree a gadget sends with one set
of limits (`Caps::HOST`, the table of ADR 0120): a broken structural rule
refuses the tree, a broken data rule is repaired and reported as a
diagnostic.

### `ts.item`

A row of a search answer or an entry of a catalog. The root of the tree
is a `ts.results` node without properties, and its children are the
`ts.item` nodes; the key of an item is its id.

| Property | Type | |
|---|---|---|
| `title` | text | required |
| `subtitle` | text | |
| `score` | int | ignored in a catalog, where the host scores each entry |
| `title-highlights`, `subtitle-highlights` | ints | UTF-16 code unit offsets the launcher draws in bold; ignored in a catalog |
| `keywords` | texts | matched after the title in a catalog |
| `icon-kind`, `icon` | text | see [Icons](#icons) |
| `action.<slot>.label`, `action.<slot>.command` | text | one pair per filled slot, see [Actions](#actions) |

A results tree holds at most 512 items; the rest are cut. The host
converts a valid item of a search answer into a `ScoredEntry` and one of
a catalog into a `CatalogEntry`
(`crates/torchsnap-host-api/src/commands/types.rs`).

### `ts.inline`

The root of an inline view, with a key of 1 to 128 bytes. Its
properties are `title` (required), `score` (0 to 1 000) and the action
pairs of `ts.item`; its one child is the content, built from the display
kinds `ts.stack`, `ts.divider`, `ts.spacer`, `ts.text`, `ts.icon`,
`ts.badge`, `ts.facts`, `ts.progress`, `ts.time`, `ts.code`,
`ts.markdown` and `ts.image`. A content node with an action property
refuses the view, and so do `ts.collection`, `ts.empty`, `ts.status`,
`ts.detail`, `ts.split`, `ts.scroll`, `ts.group`, `ts.item`,
`ts.results` and a nested `ts.inline`. Content
estimated taller than 140 points is clipped, and the validator reports
it. The host converts a valid view into an `InlineOffer` with the gadget id, key,
title, score, actions and the validated content.

### Icons

`icon-kind` is one of `hero-icon` (a Heroicons name), `data-url` (an
inline image), `asset-icon` (a path relative to the gadget root, or a
favicon reference the website-metadata service returned), `emoji` (one
emoji drawn as text) and `app-icon` (a platform application identifier,
such as a macOS bundle id); `icon` is its value. The SDK's `Icon` has
the same five cases, and the host maps them to `EntryIcon`. A favicon
reference is a `torchsnap-favicon://` URL or a path the host serves:
`website-metadata.cache-entry.favicon` is an `option<string>`, since
`torchsnap:host` may not use a `torchsnap:gadget` type (ADR 0117).
`app-icon` requires the `app-icons` permission in the manifest; the
host resolves it to an `asset-icon` pointing at the cached image, or
drops the icon if the application cannot be found or the permission is
missing (`resolve_entry_icon` in `crates/torchsnap-gadget-runtime/src/bindings.rs`).
`app-icon` never reaches the launcher as its own variant.

### Actions

Each filled slot of an item or an inline view is a pair of properties:
`action.<slot>.command` and an optional `action.<slot>.label`, where
`<slot>` is `primary` (Enter, or a click on the entry), `secondary`
(Cmd+Enter), `copy` (Cmd+C), `reveal` (Cmd+Shift+R), `delete`
(Cmd+Backspace) or `open-settings` (Cmd+,). A command is at most 4 KiB.

`command` is a gadget-defined value that says what running the
action does. The host stores it with the entry, never inspects it,
and hands it back unchanged as the `action` event of
`gadget-events.update` when the user runs the action. Its encoding is
up to the gadget. The Rust SDK encodes the gadget's `Msg` type as
JSON.

`label` is what the launcher shows. The `primary` and `secondary`
slots require one, and the launcher falls back to the entry's title
when it is missing there. For the other slots, a missing label shows
the slot's default label.

The slot alone decides how the user runs an action, and an empty slot
has no key and no footer hint. The same command may fill several slots.
Outside macOS, Ctrl takes the place of Cmd. The default labels are
"Copy", "Reveal in Finder", "Delete" and "Open settings", the same
English text on every platform. The launcher owns the default labels
(`action_label` in
`crates/torchsnap-app/src/shared/launcher_parts/slots.rs`).

The host keeps the actions as `Action<C>` and `EntryActions<C>`
(`crates/torchsnap-host-api/src/commands/types.rs`), generic over the command type.
The host holds commands as `String`. Native gadgets use their own
type through the typed `Search` trait, which encodes it to a
`String`. The launcher receives each action as `{ slot, label }` in
slot order, without the command.

## Catalog mode

A WASM gadget publishes its catalog with the imported, ungated
`catalog.publish(entries: tree)`: a `ts.results` tree of `ts.item`
nodes, the whole list, which replaces the one published before; an
empty tree clears it (ADR 0121). The host validates the tree like the
rows of a search answer, keeps the entries per instance in a
`PublishedCatalog` and drops them when the gadget stops. A refused tree
leaves the previous entries in place and writes a `gadget.catalog` warn
record; it never traps the call. `publish` answers with a
`publish-outcome`: `accepted` (the host took the catalog), `cut` (how
many items past the cap of 512 the host cut, zero for a refused
catalog), `reason` (why the host refused it, `none` when it took it)
and `props`. Native gadgets return `Vec<CatalogEntry>` from
`entries()`.

The host runs nucleo fuzzy matching against `title + keywords` of every
entry. A keyword hit is scored but not highlighted.

## Query mode

`query.answer(request: query-request) -> query-response`. Called on every
keystroke without a prefix and behind each prefix the gadget described.
The gadget scores its own results. `query.describe() -> query-info` runs
once after `enable`; the `prefixes` of its answer are what the host
routes by until the gadget is disabled.

### `query-request`, `query-info` and `query-response`

```wit
record query-request {
  query: string,
  matched-prefix: option<string>,  // one of query-info.prefixes, when the query came behind it
  props: list<prop>,
}

record query-info {
  prefixes: list<string>,
  props: list<prop>,
}

record query-response {
  results: option<tree>,   // a ts.results tree of ts.item nodes
  inline: option<tree>,    // a ts.inline tree; needs the inline-view permission
  wake-gadget: bool,       // call gadget-events.update again
  props: list<prop>,
}
```

`results: none` means the gadget takes no part in the list: the host
sends no batch for it, and on a rerun the rows it sent before stay.
`some` with no items is an answer of no rows, which removes the rows it
sent before. `inline: none` takes the gadget's inline view back for the
query, on a rerun too. `wake-gadget` says that tasks `answer` started
were still ready when the call had to stop, or asked for effects that
leave with an update, so the host calls `gadget-events.update` again
(`lift_search_response` in `wasm/bindings.rs`).

The bridge checks both trees (`convert_answer` in `wasm/ui_tree.rs`)
and maps the answer to `Option<GadgetResponse>`:

| Answer | Host |
|---|---|
| no valid rows tree, no inline view, no `inline-view` permission | `None` |
| rows, no inline view, no `inline-view` permission | `Some(GadgetResponse::Results(rows))` |
| any answer of a gadget with the permission | `Some(GadgetResponse::WithInline { inline, results })` |

`inline` is an `InlineAnswer`: `None` (the gadget offers none, or takes
its offer back), `Offer` or `Refused` with the rule the view broke. A
refused rows tree counts as no rows tree. An inline view of a gadget
without the permission is dropped with a `gadget.ui` warn record.

## Execution

When the user runs an
action, `WasmGadgetBridge` sends the action's `command` to the gadget as
the `action` event of `gadget-events.update`, alone in its own call on
the gadget's lane, and reads the effects of the answer. The gadget
receives neither the entry nor the slot. `LauncherPort::execute(source,
entry_id, slot, stamp)` names the entry, the slot and the key press. The
host looks up the entry of the current search by `(source, entryId)` and
passes the command in that slot. If the entry is gone or the slot is
empty, the host logs it and the launcher stays open without a call to
the gadget. An action of the inline view names `(source, key, serial)`
instead (`GadgetHost::execute_inline`); a serial that is not the one of
the view on screen runs nothing.

The host's `ErasedSearch` trait (a supertrait of `Gadget`) has
`execute(&self, command: &str) -> anyhow::Result<NativeOutcome>`. Its
typed counterpart `Search` has `execute(&self, command: Self::Command)`,
and a blanket impl decodes the JSON string into `Self::Command` before
calling it. A `NativeOutcome` holds `effects: Vec<Effect>` and an
optional `HostEffect` (`Quit`, `ShowSettings`, `ShowDevtools`), which
only a native gadget can set.

### `effect`

```wit
variant effect {
  dismiss,                    // hide the launcher
  close-view,                 // Escape on an empty query inside a view
  open-view(view-request),
  open-settings,              // the Settings window on this gadget's section
  show-message(string),
  set-query(string),
  select(string),             // key of an item or the inline
  rerun-query,                // ask this gadget's query again
  report-problem(string),     // a failure Settings show on the gadget's card
  clear-problem,              // remove the problem the gadget reported
  extension(extension),
}
```

A call answers with one list of effects per command (`list<list<effect>>`).
The host judges a list as a whole: a list that holds an `extension` it
does not know is dropped with every effect in it, unless the extension's
`args` carry `optional: flag(true)`, and the other lists stay. The drops of
one call are one warn record, with the counts per extension kind
(`outcome_of` in `wasm/bindings.rs`).

`GadgetHost::execute` holds the effects of a result action against the
result entry point (`apply_effects` in `crates/torchsnap-gadget-host/src/lib.rs`). It keeps
`dismiss`, `open-view` and `show-message` for the launcher, runs
`open-settings` itself and replaces it with `dismiss`, records a
`report-problem`, removes it on `clear-problem` and asks for a rerun on
`rerun-query`. An action of an inline view takes the same path
(`execute_inline`). A shortcut honours `open-settings` and `open-view`,
`rerun-query`, `report-problem` and `clear-problem`. Every other effect
is dropped with one `gadget.effect` warn record per kind. The launcher
adapter turns the kept effects into its `PostAction`
(`convert_effects`): `dismiss` hides the launcher, and `open-view` opens
the gadget's view in the result list's place, or says
`<gadget>: this view is not available` for one the gadget does not list
(ADR 0124). A `show-message` is the action's failure: the launcher shows
`<entry title> failed: <text>` in its footer. The table of every entry
point is in the author guide,
[Effects](../api/gadget-development.md#effects).

`view-request` carries `view`, `argument`, `query` and `props`; the
launcher opens the view with the argument and the query (ADR 0124).

A failure of the call itself (an `err` from `update`, a trap, a call
that does not answer in time) reaches the launcher as the error of the
action, which it shows in the same footer line.

## The `gadget-events` export

`gadget-events` carries everything gadget-wide that is not a query.

```wit
update: func(request: update-request) -> result<gadget-update, string>;
stats: func(request: stats-request) -> result<tree, string>;
```

`update` gets every event that waited, oldest first, in an
`update-request { events, props }`. The host calls it once with no events
right after `query.describe`, for the effects of the start and the first
subscription list.

```wit
variant gadget-event {
  action(string),               // the command of an action on a result
  settings-action(string),      // the id of a settings page action item
  setting-changed(setting-change),
  shortcut(string),             // a shortcut id from [shortcuts]
  scheduled(string),            // a schedule id from [schedules.<id>]
  completed(u64),               // a request is done; read it with http.take, command.take or website-metadata.take-fetch
  tick(string),                 // the key of a timer that fired
  extension(extension),
}

record gadget-update {
  effects: list<list<effect>>,       // one list per command
  subscriptions: list<subscription>, // the gadget's subscriptions from now on
  wake: list<session-id>,
  wake-gadget: bool,                 // tasks are still ready: call update again
  props: list<prop>,
}
```

`wake` names sessions of this gadget whose tasks were woken in the call.
Tasks of the gadget itself are announced by `wake-gadget`, which also
says that gadget-scope tasks are still ready after the SDK's round bound.

`stats` answers a settings page `stats` item. The request holds the
item's `id` and `props`, and the answer is a tree of one `ts.facts`
node, each fact a row.

### Subscriptions

```wit
record timer { key: string, interval-ms: u32, props: list<prop> }

variant subscription {
  every(timer),
  selection,
  setting(string),
  extension(extension),
}
```

The host replaces the whole list with every `gadget-update`. At gadget
scope only `every` runs: a timer that keeps its key and interval keeps
its phase, the interval is at least 50 ms, a gadget keeps at most 16
timers and the first entry of a key wins. `selection`, `setting` and
extension kinds are dropped with a warn record (`wasm/timer_set.rs`).

### Open records

`extension { kind, args: list<prop> }` carries a kind that a typed case
does not cover, and several records end in `props: list<prop>` so they
can grow (ADR 0115). A `prop` is a `name` and a `value` of the `tree`
interface (`text`, `int`, `float`, `flag`, `nodes`, `texts`, `ints`,
`floats`, `data`). The records of the host package end in `props` too,
with the host package's own `prop` (`text`, `int`, `float`, `flag`,
`texts`, `data`), since a package may not use another package's types:
`http-request`, `http-response`, `command-options`, `command-result`,
`file-metadata`, `cache-entry` and `frecency-item`. A host ignores a
property it does not know, and so does a gadget. The host writes a warn
record for the `props` of an `open-view` request it gets (`outcome_of`
in `wasm/bindings.rs`) and drops an extension subscription with a warn
record; the SDK drops an extension event with a warn record
(`adapter.rs` `decode_event`).

Every error variant of the host package ends in `other(string)`, the case
for a failure no other case names.

## Views (`ui` export)

The `ui` export of `torchsnap-gadget.wit` carries a gadget's views (ADR
0124). `ui-host.notify` is its import.

```wit
describe: func() -> list<view-info>;
open: func(session: session-id, request: open-request) -> result<view-update, string>;
update: func(session: session-id, events: list<event>, state: host-state) -> result<view-update, string>;
close: func(session: session-id, info: close-info);
```

`describe` runs once after `enable` and `query.describe`, before
the gadget takes part in any query. Each `view-info` holds the view's
`name`, its `title` (what people call it; the host cleans it, cuts it at
40 characters and shows `name` without one), its `prefix`, and
`record-frecency`. The host mints a
`session-id` (a `u64`, never reused while the process runs) for each open
view, calls `open` once, `update` with every event that waited, oldest
first, and `close` when the session ends. An `err` from `open` opens
nothing, and the host shows the text. `ui-host.notify(session, message)`
queues a message for one session of the gadget, or for all of them with
`none`, and returns at once.

`open-request` holds the `view` name, the `argument` of the
`view-request` that opened it, the launcher's `query`, an optional
`collection-state` and `props`. `close-info` holds `props`. `host-state` carries what the host owns for the next
tree:

| Field | Meaning |
|---|---|
| `resend` | The host refused the previous tree, so the next tree is sent even when it did not change, with every image it names. |
| `collection.start`, `collection.count` | The first item the host wants and how many from there, counted in items. Section headers are not counted. |
| `collection.selected` | The key of the selected item, if one is selected. |
| `collection.props` `visible-start`, `visible-count` | The items the launcher shows now, which the SDK sends the images of first. |
| `props` `images-missing` | Image keys whose bytes reached the host and were dropped there, which the SDK sends again. |

An `event` is `query-changed`, `selection-changed` (the key of the
selected stop, an item or the inline, or `none`), `action` (the command
of the action the user ran), `tick` (a timer's key), `setting-changed`,
`message` (queued by `notify`), `completed` (a request of a task of the
session) or `extension`. A `view-update` holds `render` (the whole tree,
or `none` to leave what the host shows as it is), `images` (`image-bytes`
not sent before in the session), `effects`, `subscriptions`, `wake` (the
sessions of the gadget whose tasks were woken in the call: the host reads
the first 8, ignores an id that names no open view, and calls a view
that names its own id again after 50 ms) and `wake-gadget`, which the SDK
sets after a `to_gadget` so the host calls `gadget-events.update` next. In a view
`subscription.selection` and `subscription.setting` are honoured.

### View trees

The validator checks a view's tree with `validate_view` against
`Caps::HOST`. A valid view holds display nodes above, an optional
`ts.inline`, display nodes between, at most one `ts.collection`, display
nodes after, at most one `ts.status` and, last, an optional `ts.split`.

| Kind | Properties and children |
|---|---|
| `ts.collection` | `label` (required), `layout` (`rows` or `grid`), `row-size` (`single`, `double`, `triple`), `cell-size` (`small`, `medium`, `large`), `aspect` (`square`, `landscape`, `portrait`), `initial`, `filter` (`gadget` or `matcher`), `loading`, `empty` (a `ts.empty`), `section-titles`, `section-firsts`, `total`, `offset`, `selected-index`, `select-index`, `initial-index`, `matcher-applied`, `no-matches`. Its children are `ts.item` nodes. |
| `ts.item` in a collection | The properties of a result row, and `accessories` (at most three nodes) and `cell` (a grid's cell content, which a list's row ignores). |
| `ts.empty` | `title` (required), `description`, `icon-kind`, `icon`, and in a collection's `empty` the `action.primary` pair. |
| `ts.status` | `text` (required), one caption line. |
| `ts.split` | `share` (`third`, `two-fifths`, `half`) and two children: the first pane, which holds the collection when the view has one, and the second, a `ts.detail` or display content. |
| `ts.detail` | `for`, the key of the item it shows, and one content child. |
| `ts.scroll` | One child; it needs a key. |
| `ts.group` | `title` (required) and display-node children. |
| `ts.code` | `text` (required) and `wrap`. |
| `ts.markdown` | `source` (required). |
| `ts.image` | `source-kind` (`asset` or `key`) and `source` (both required), `alt`, `decorative` and `fit` (`contain` or `cover`). |

`ts.icon` has an optional `label`, which a screen reader speaks. An icon
without one is skipped.

How a collection travels:

- `total` is the number of items of the whole list, and `offset` is the
  index of the first item the tree carries. An offset without a total,
  or items from the offset on that do not fit the total, refuses the
  tree. A list sent whole has neither.
- `section-titles` and `section-firsts` name the same sections, with the
  index of each section's first item in the whole list. The table always
  goes whole. A table that does not fit the items refuses the tree. A
  section that holds no item is dropped, and sections past the 4 096th
  join the last one.
- `selected-index` answers the host's selected key, `select-index` the key
  of a `select` effect of the call, and `initial-index` the collection's
  `initial` key. An index outside the list is ignored.
- `matcher-applied` says the SDK filtered the list with the matcher, so
  the host does not filter it again. `no-matches` says the filter left
  nothing.
- An item that cannot be used (a key that is empty, over 128 bytes or
  repeated, or an action over 4 KiB) keeps its index as an inert slot.
  An item with a usable key and a blank title stays an item, and the
  host draws a placeholder title. In a result list's tree both are
  dropped.

An image names its pixels by `source-kind`: `asset` is a path inside the
gadget's package, `key` names bytes the session sent in a `view-update`'s
`images`. A tree names at most 256 image sources, and the rest show the
host's placeholder. An image needs `alt` or `decorative`, or the tree is
refused. The host keeps the bytes of every key the trees from the shown
one to the newest name, 8 MiB per image and 32 MiB per session.

The effects of a view's calls are judged by the call: see
[What a view's calls may ask for](../api/gadget-development.md#what-a-views-calls-may-ask-for).

## Requests

`torchsnap:host/requests` holds `request-id` (a `u64` the host mints per
gadget when a request starts), `start-error`, `start-sleep(duration-ms)`
and `cancel(request)`. A sleep lasts at least 50 ms and has no outcome to
take. `cancel` stops the work, and no `completed` event follows; an
unknown id is ignored.

The interfaces that start work on a capability have their own records, a
`start` and a `take`:

| Interface | Start | Take |
|---|---|---|
| `http` | `start(http-request)` | `take(request)` |
| `command` | `start(binary, command-options)` | `take(request)` |
| `website-metadata` | `start-fetch(domain)` | `take-fetch(request)` |

A `start` returns a `request-id` or a `start-error`, which says why the
host did not start the request: `permission-denied`, `invalid-argument`,
`busy`, `not-in-call` or `other`. After `completed(id)` arrived, `take`
returns the outcome once; `none` when it was taken already or the call
that delivered the event has returned. A gadget that imports `http`
without `[permissions.http]` origins, or `command` without a
`[[permissions.command]]` rule, is refused at load.

## Host wire types

The host augments scored entries with their source gadget and sends
them to a `ResultSink` (`crates/torchsnap-host-api/src/commands/types.rs`).

### `SourcedEntry`

```rust
pub struct SourcedEntry {
    pub source: String,        // gadget id
    #[serde(flatten)]
    pub inner: ScoredEntry,
}
```

Gadgets never set `source`. The host attaches it via
`SourcedEntry::new(source, scored)`, preventing one gadget from
spoofing another gadget's id. Sort order is `score DESC, source ASC, id ASC` via
`cmp_sort_key`; `compare_entries` in
`crates/torchsnap-app/src/windows/launcher/results.rs` sorts the same
way.

### `ResultSource`

```rust
enum ResultSource {
  Gadget { id: String },
  Catalog,
}
```

`Catalog` is one aggregated batch mixing rows from every catalog-
providing gadget, not per-gadget: it replaces the catalog layer
wholesale on each query. `Gadget { id }` is one batch from one query
gadget.

### `InlineView`

```rust
pub struct InlineView {
    pub serial: u64,                 // names this showing of the view
    pub offer: Arc<InlineOffer>,     // owner, key, title, score, actions, content
    pub refreshed: bool,             // it replaced a view on screen after a rerun
}
```

The winning inline view of a search. Running one of its actions
presents the serial back, so a key press meant for an earlier view runs
nothing.

### `SearchMessage`

```rust
enum SearchMessage {
  SearchResults {
    source: ResultSource,
    entries: Vec<SourcedEntry>,
    matched_prefix: Option<String>,
  },
  Inline(Option<InlineView>),        // not serialized
  Note { gadget: String, text: String }, // not serialized
  Refreshed {
    source: String,
    entries: Vec<SourcedEntry>,
  },
  Done,
}
```

The launcher keys its batches by `source`, replaces that source's
batch on each new `SearchResults`, and stops when `Done` arrives.
`matched_prefix` is set when a prefix-routed query exclusively reached
this gadget (ADR 0012). `Inline` carries the inline view that wins, or
`None` when no gadget offers one; the first one of a search is
definitive, and the launcher keeps the previous search's view, marked
stale, until it arrives or `Done` does. `Note` is a line for the footer
about something the host refused, such as an inline view, naming the
gadget. `Refreshed` is a gadget's answer to its own `rerun-query`:
its entries replace the ones the launcher holds for that gadget
(ADR 0119). `Inline` is not serialized, since an inline view's
commands never reach the launcher, and `Note` is not either.

## Settings

### `setting-changed`

The `setting-changed` event of `gadget-events.update` carries a
`setting-change { key, value }`. `key` is namespace-relative (the
`gadgets.<id>.` prefix is stripped before the call); `value` is a
JSON-encoded string matching the encoding `settings::get` uses on the
read side.

### `settings::get(key) -> option<string>`

Returns the JSON-encoded value or `none` if the key has never been
written (neither by a `[settings]` manifest default nor by a runtime
write). The gadget parses the JSON itself; the
`torchsnap-gadget-sdk` `settings::get<T>` /
`settings::get_or<T>` / `settings::get_or_else<T>` helpers
(`gadgets/gadget-sdk/src/settings.rs`) fold the parse step into the
call. The interface needs no permission.

Settings defaults declared in `manifest.toml` `[settings]` are
seeded into the host store on first load (existing user values
never overwritten).

### Settings page items

A `stats` item reaches `gadget-events.stats(stats-request)`, and an
`action` item the `settings-action(id)` event of `gadget-events.update`,
each with the item's `id`. A stats answer is one `ts.facts` tree; the
host reads each fact as a row of a label and a text, and a tree the
validator refuses is the item's error (`convert_stats` in
`wasm/ui_tree.rs`). The bridge reads the first `show-message` of an
action's answer as its failure, honours `rerun-query`, `report-problem`
and `clear-problem`, and drops the rest (`judge_settings_action` in
`wasm/judge.rs`). A native gadget answers both in its own
`Gadget::stats` and `Gadget::settings_action` (see
[05-gadget-messaging.md](05-gadget-messaging.md)).

## Conversions

- Highlight positions: the vocabulary says UTF-16 code unit offsets
  (`title-highlights`, `subtitle-highlights`). The Rust host wraps them in a
  `Utf16Positions` newtype, and the launcher adapter converts them to
  char indices (`utf16_to_char_indices`).
- Type sync: the host Rust structs of rows, entries and inline views
  are built from the validated trees by hand (`wasm/ui_tree.rs`,
  `wasm/published_catalog.rs`); `vocabulary.json` and `vocabulary.rs`
  are kept equal by a test.
