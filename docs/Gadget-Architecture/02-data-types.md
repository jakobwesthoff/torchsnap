# Gadget Data Types

The canonical names live in the WIT of `gadgets/gadget-sdk/wit/`:
`torchsnap-gadget.wit` (package `torchsnap:gadget`) and
`deps/host/host.wit` (package `torchsnap:host`). Where the Rust host
keeps a parallel definition (richer or differently shaped), it lives
in `crates/torchsnap-core/src/commands/types.rs`. The model types the
host and the SDK share without a WIT boundary in between (`Effect`,
`ViewRequest`, `Cmd`, `Sub`) live in the crate `gadgets/gadget-ui/`. The
launcher window has its own copies in
`crates/torchsnap-app/src/ports/launcher.rs`; the adapter in
`crates/torchsnap-app/src/adapters/launcher.rs` converts between them.

This document covers the types gadgets exchange with the host:
search results, action descriptors, icons, effects, the events of
`gadget-events`, and ancillary settings shapes.

## Where the types live

| Concept | WIT (guest-visible) | Host Rust |
|---|---|---|
| Catalog entry | `search.catalog-entry` | `CatalogEntry` |
| Pre-scored entry | `search.scored-entry` | `ScoredEntry` |
| Search return value | `search.search-response` | `Option<GadgetResponse>` |
| Action | `types.action` | `Action<C>` |
| Actions of an entry | `types.entry-actions` | `EntryActions<C>` |
| Action slot | (the fields of `entry-actions`) | `Slot` |
| Icon | `types.entry-icon` | `EntryIcon` |
| Effect | `ui-types.effect` | `Effect` (`torchsnap-gadget-ui`) |
| Subscription | `ui-types.subscription` | read by `TimerSet` (`wasm/timer_set.rs`) |
| Event to a gadget | `gadget-events.gadget-event` | `Event` of the lane (`wasm/runtime/lane.rs`) |
| A gadget's answer to events | `gadget-events.gadget-update` | `GadgetUpdate` (generated bindings) |
| Stats row | `gadget-events.stat-row` | `StatLine` |
| Property list | `tree.prop`, `tree.value` | `Prop`, `Value` (`torchsnap-gadget-ui`) |

## Shared types (`types` interface)

Defined in their own interface so host imports and guest exports can
both `use` them and resolve to the same generated Rust type.

### `entry-icon`

```wit
variant entry-icon {
  hero-icon(string),   // Heroicons name, e.g. "x-circle"
  data-url(string),    // base64-encoded inline image
  asset-icon(string),  // path relative to gadget archive root (gadget-produced),
                       // or a favicon reference (host-produced, from website-metadata)
  emoji(string),       // single Unicode emoji rendered as text
  app-icon(string),    // platform application identifier, e.g. a macOS bundle id
}
```

The host mirrors this 1:1 in `EntryIcon`. `asset-icon` is what
gadgets use for bundled icon assets (as relative paths within
their archive) and for the favicons the website-metadata service
returns: `website-metadata.cache-entry.favicon` is an
`option<string>` reference (a path the host serves or a
`torchsnap-favicon://` URL), since `torchsnap:host` may not use a
`torchsnap:gadget` type (ADR 0117). `app-icon` requires the
`icon-cache` permission in the manifest; the WASM response pass
resolves it to an `asset-icon` pointing at the cached image, or drops
the icon if the application cannot be found or the permission is
missing (`resolve_entry_icon` in
`crates/torchsnap-core/src/wasm/bindings.rs`). `app-icon` never reaches
the launcher as its own variant.

### `action`

```wit
record action {
  label: option<string>,
  command: string,
}
```

`command` is a gadget-defined value that says what running the
action does. The host stores it with the entry, never inspects it,
and hands it back unchanged as the `action` event of
`gadget-events.update` when the user runs the action. Its encoding is
up to the gadget. The Rust SDK encodes the gadget's `Msg` type as
JSON.

`label` is what the launcher shows. The `primary` and `secondary`
slots require one, and the launcher falls back to the entry's title
when it is missing there. For the other slots, `none` shows the
slot's default label.

### `entry-actions`

```wit
record entry-actions {
  primary: option<action>,        // Enter, or a click on the entry
  secondary: option<action>,      // Cmd+Enter
  copy: option<action>,           // Cmd+C
  reveal: option<action>,         // Cmd+Shift+R
  delete: option<action>,         // Cmd+Backspace
  open-settings: option<action>,  // Cmd+,
}
```

The slot alone decides how the user runs an action. The order of
the fields has no meaning, and an empty slot has no key and no
footer hint. The same command may fill several slots. Outside macOS,
Ctrl takes the place of Cmd. The default labels for `none` are
"Copy", "Reveal in Finder", "Delete" and "Open settings", the same
English text on every platform. The launcher owns the default
labels (`action_label` in
`crates/torchsnap-app/src/shared/launcher_parts/slots.rs`).

The host mirrors both records as `Action<C>` and `EntryActions<C>`
(`crates/torchsnap-core/src/commands/types.rs`), generic over the command type.
The host holds commands as `String`. Native gadgets use their own
type through the typed `Search` trait, which encodes it to a
`String`. The launcher receives each action as `{ slot, label }` in
slot order, without the command.

## Catalog mode

<!-- docs-rewrite: changes with R4 -->
`search::entries() -> list<catalog-entry>`. Returned by gadgets that
hand the host a finite, pre-known list. The host runs nucleo fuzzy
matching and produces `scored-entry`-shaped results internally.

```wit
record catalog-entry {
  id: string,
  title: string,
  subtitle: option<string>,
  icon: option<entry-icon>,
  keywords: list<string>,
  actions: entry-actions,
}
```

`keywords` is the catalog-only fallback match target: scored against
`title + keywords`, but match positions on keyword hits are not
highlighted. The host `CatalogEntry<C>`
(`crates/torchsnap-core/src/commands/types.rs`) has the same fields, with
`actions: EntryActions<C>`.

## Query mode

<!-- docs-rewrite: changes with U3 -->
`search::search(query, matched-prefix) -> search-response`. Called on
every keystroke. The gadget scores its own results.

```wit
record scored-entry {
  id: string,
  title: string,
  subtitle: option<string>,
  icon: option<entry-icon>,
  score: u32,
  title-highlight-positions: list<u32>,    // UTF-16 code unit offsets
  subtitle-highlight-positions: list<u32>, // UTF-16 code unit offsets
  actions: entry-actions,
}
```

Anything the gadget needs to run an action travels in the commands of
the entry's actions. The host `ScoredEntry<C>` carries them in
`actions: EntryActions<C>`, and no command reaches the launcher.

The host `ScoredEntry` uses a `Utf16Positions` newtype around the
highlight offsets and implements `FrecencyTarget` so the host can
apply frecency bonuses after the gadget returns.

### `search-response`

```wit
variant search-response {
  nothing,                              // gadget has nothing for this query
  results(list<scored-entry>),
  nothing-and-wake,                     // as nothing, and call update again
  results-and-wake(list<scored-entry>), // as results, and call update again
}
```

Gadgets that don't participate in this keystroke should return
`nothing`. Returning `results([])` is semantically different: it
says the gadget participated and explicitly produced zero results,
which removes the source's earlier rows from the launcher. The two
`-and-wake` cases say that tasks the search started are still ready
after the SDK's round bound, so the host calls `gadget-events.update`
again (`search_wakes` in `wasm/bindings.rs`). The bridge maps
`search-response` to `Option<GadgetResponse>`:

| WIT | Host |
|---|---|
| `nothing`, `nothing-and-wake` | `None` |
| `results(xs)`, `results-and-wake(xs)` | `Some(GadgetResponse::Results(xs))` |

`GadgetResponse::CustomUI` and `InlineUI` carry a view name, a JSON
`data` payload and result rows. Only a native gadget can return them; a
WASM gadget has no such case since 0.4.0 (ADR 0117). See ADR 0021 for
the structured-variants design and ADR 0008 for the two-tier display
rationale.

## Execution

The host does not call `search::execute`. When the user runs an
action, `WasmGadgetBridge` sends the action's `command` to the gadget as
the `action` event of `gadget-events.update`, alone in its own call on
the gadget's lane, and reads the effects of the answer. The gadget
receives neither the entry nor the slot. `LauncherPort::execute(source,
entry_id, slot, stamp)` names the entry, the slot and the key press. The
host looks up the entry of the current search by `(source, entryId)` and
passes the command in that slot. If the entry is gone or the slot is
empty, the host logs it and the launcher stays open without a call to
the gadget.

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
  close,                      // Escape on an empty query inside a view
  open-view(view-request),
  open-settings,              // the Settings window on this gadget's section
  show-message(string),
  set-query(string),
  select(string),             // key of an item or the inline
  refresh-search,             // ask this gadget's search again
  report-problem(string),     // a failure Settings show on the gadget's card
  extension(extension),
}
```

`GadgetHost::execute` holds the effects of a result action against the
result entry point (`apply_effects` in `gadget_host.rs`). It keeps
`dismiss`, `open-view` and `show-message` for the launcher, runs
`open-settings` itself and replaces it with `dismiss`, records a
`report-problem` and asks for a refresh on `refresh-search`. A shortcut
honours `open-settings` and `open-view`, `refresh-search` and
`report-problem`. Every other effect is dropped with one `gadget.effect`
warn record per kind. The launcher adapter turns the kept effects into
its `PostAction` (`convert_effects`): `dismiss` hides the launcher, and
`open-view` shows the footer note that the view is not available yet
(ADR 0078). A `show-message` is the action's failure: the launcher shows
`<entry title> failed: <text>` in its footer. The table of every entry
point is in the author guide,
[Effects](../api/gadget-development.md#effects).

<!-- docs-rewrite: changes with U4 -->
`view-request` carries `view`, `argument`, `query` and `props`. No
window draws gadget views yet.

A failure of the call itself (an `err` from `update`, a trap, a call
that does not answer in time) reaches the launcher as the error of the
action, which it shows in the same footer line.

## The `gadget-events` export

`gadget-events` carries everything gadget-wide that is not a search.

```wit
describe: func() -> gadget-info;
update: func(events: list<gadget-event>) -> result<gadget-update, string>;
stats: func(item: string) -> result<list<stat-row>, string>;
```

`describe` runs once right after `enable`. Its `gadget-info` holds the
`prefixes` the gadget answers to and a `props` list. The host routes by
those prefixes until the gadget is disabled.

`update` gets every event that waited, oldest first. The host calls it
once with no events right after `describe`, for the effects of the
start and the first subscription list.

```wit
variant gadget-event {
  action(string),               // the command of an action on a result
  settings-action(string),      // the message value of a settings page action item
  setting-changed(setting-change),
  shortcut(string),             // a shortcut id from [shortcuts]
  scheduled(string),            // a task id from [[tasks]]
  completed(u64),               // a request is done; read it with requests.take-*
  tick(string),                 // the key of a timer that fired
  extension(extension),
}

record gadget-update {
  effects: list<effect>,
  subscriptions: list<subscription>, // the gadget's subscriptions from now on
  wake: list<session-id>,
  wake-gadget: bool,                 // tasks are still ready: call update again
  props: list<prop>,
}
```

<!-- docs-rewrite: changes with U6 -->
`wake` names sessions of views, which do not exist yet; the SDK sends
it empty.

`stats` answers a settings page `stats` item by its `message` value
with `stat-row { label, value }` rows.

### Subscriptions

```wit
record timer { key: string, milliseconds: u32 }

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
`floats`, `data`). The host writes a warn record for the `props` of an
`open-view` request it gets (`outcome_of` in `wasm/bindings.rs`) and
drops an extension subscription with a warn record; the SDK drops an
extension event with a warn record (`adapter.rs` `decode_event`).

## Requests (`torchsnap:host/requests`)

`start-http(http-request)`, `start-command(binary, command-options)`,
`start-metadata(domain)` and `start-sleep(milliseconds)` return a
`request-id` (a `u64` the host mints per gadget) or the reason the host
did not start the request. `cancel(id)` stops the work, and no
`completed` event follows. After `completed(id)` arrived, `take-http`,
`take-command` and `take-metadata` return the outcome once; `none` when
it was taken already or the call that delivered the event has returned.
The records of the requests (`http-request`, `http-response`,
`http-error`, `command-options`, `command-result`, `command-error`) live
in the type-only interfaces `http-types` and `command-types`.

## Host wire types

The host augments scored entries with their source gadget and sends
them to a `ResultSink`. These types are serialize-only on the Rust side
(defined in `crates/torchsnap-core/src/commands/types.rs`).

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

### `GadgetViewRef`

```rust
pub struct GadgetViewRef {
    pub gadget_id: String,
    pub view: String,
    pub data: Option<serde_json::Value>,
}
```

Carried inside `SearchMessage` whenever a native gadget returned
`CustomUI` or `InlineUI`. The launcher adapter drops it.

### `SearchMessage`

```rust
enum SearchMessage {
  SearchResults {
    source: ResultSource,
    entries: Vec<SourcedEntry>,
    custom_gadget_view: Option<GadgetViewRef>,
    inline_gadget_view: Option<GadgetViewRef>,
    matched_prefix: Option<String>,
  },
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
this gadget (ADR 0012). `Refreshed` is a gadget's answer to its own
`refresh-search`: its entries replace the ones the launcher holds for
that gadget (ADR 0119).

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
call. The interface needs `[permissions] settings = true`.

Settings defaults declared in `manifest.toml` `[settings]` are
seeded into the host store on first load (existing user values
never overwritten).

### Settings page items

A `stats` item reaches `gadget-events.stats(item)`, and an `action` item
the `settings-action(item)` event of `gadget-events.update`, each with
the item's `message` value. The bridge reads the first `show-message`
of an action's answer as its failure, honours `refresh-search` and
`report-problem`, and drops the rest (`judge_settings_action` in
`wasm/judge.rs`). A native gadget answers both through
`handle_message` (see [05-gadget-messaging.md](05-gadget-messaging.md)).

## Legacy exports

<!-- docs-rewrite: changes with R6 -->
`messaging.handle-message(method, payload) -> result<string, string>`,
`tasks.run-task(task-id) -> result<_, string>`,
`setting-events.on-setting-changed(key, value)`,
`shortcuts.shortcut-pressed(id) -> result<list<effect>, string>` and
`search.execute(command) -> result<list<effect>, string>` stay in the
WIT. The host does not call them: settings page items, scheduled tasks,
setting changes, shortcuts and actions arrive through `gadget-events`.

## Known gaps

- Highlight positions: the WIT contract says UTF-16 code unit
  offsets (`title-highlight-positions`,
  `subtitle-highlight-positions`). The Rust host wraps them in a
  `Utf16Positions` newtype, and the launcher adapter converts them to
  char indices (`utf16_to_char_indices`). Historical TODOs in the
  codebase noted nucleo grapheme-index issues; verify with the current
  scoring pipeline if you touch highlighting.
- Type sync: WIT records and host Rust structs are kept in sync by
  hand.
