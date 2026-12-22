# Gadget Data Types

The canonical names live in the WIT of `gadgets/gadget-sdk/wit/`:
`torchsnap-gadget.wit` (package `torchsnap:gadget`) and
`deps/host/host.wit` (package `torchsnap:host`). Where the Rust host
keeps a parallel definition (richer or differently shaped), it lives
in `crates/torchsnap-gadget-services/src/host_api/commands/types.rs`. The model types the
host and the SDK share without a WIT boundary in between (`Effect`,
`ViewRequest`, `Cmd`, `Sub`, the rows and their wire tree) live in the
crate `gadgets/gadget-ui/`. The tree of primitives, its props, `Icon`,
`Actions` and the shared components live in `gadgets/ui-kit/`
(`torchsnap-ui-kit`), and the host's decode and checks of every tree in
`gadgets/gadget-ui-host/`. The
launcher window has its own copies in
`crates/torchsnap-app/src/ports/launcher.rs`; the adapter in
`crates/torchsnap-app/src/adapters/launcher.rs` converts between them.

This document covers the types gadgets exchange with the host:
trees of rows, catalog entries and inline views, actions, icons,
effects, the events of `gadget-events`, and ancillary settings shapes.

## Where the types live

| Concept | WIT (guest-visible) | Host Rust |
|---|---|---|
| Tree | `tree.tree`, a `string` of JSON | `TreeJson` (`torchsnap-gadget-ui`, `wire.rs`) |
| Argument of an extension | `ui-types.extension-arg`, `ui-types.extension-value` | `ExtensionArg`, `ExtensionValue` (`torchsnap-gadget-ui`) |
| Answer to a query | `query.query-response` | `Option<GadgetResponse>` |
| Rows of a query answer | a tree `{"items": [...]}` in `query-response.results` | `ScoredEntry` |
| Inline view | an inline tree in `query-response.inline` | `InlineTree`, then `InlineOffer`, `InlineAnswer` |
| Catalog | a tree `{"items": [...]}` passed to `catalog.publish`, which answers with a `publish-outcome` | `CatalogEntry` in `PublishedCatalog` (`crates/torchsnap-gadget-runtime/src/published_catalog.rs`) |
| Action, action slots | the `actions` object of an item and of an inline view, one `{command, label, destructive}` object per slot | `Action<C>`, `EntryActions<C>`, `Slot` (the kit's) |
| Icon | the `icon` object, such as `{"hero_icon": "bolt"}` | `Icon` (the kit's) |
| Effect | `ui-types.effect`, one flat list per answer | `Effect` (`torchsnap-gadget-ui`) |
| Subscription | `ui-types.subscription` | read by `TimerSet` (`crates/torchsnap-gadget-runtime/src/timer_set.rs`) |
| Event to a gadget | `gadget-events.gadget-event`, in an `update-request` | `Event` of the lane (`crates/torchsnap-gadget-runtime/src/runtime/lane.rs`) |
| A gadget's answer to events | `gadget-events.gadget-update` | `GadgetUpdate` (generated bindings) |
| A stats item | a display-only tree of primitives, the answer of `gadget-events.stats` | `Primitive<String>`, read as `Root::Stats` (`crates/torchsnap-gadget-host/src/lib.rs`) |
| A view's tree | a tree of primitives in `view-update.render` | `Primitive<String>`, read as `Root::View`, then `ViewTree` (`crates/torchsnap-gadget-services/src/host_api/views/tree.rs`) |

## Trees (`tree` interface)

Rows, a catalog, an inline view, a view and a stats item cross the
boundary as trees (ADR 0035). In WIT a tree is `type tree = string`:
the JSON text of the tree (ADR 0050). The rows of a search answer and of
a catalog are a tree of their own shape (see [Rows](#rows)). A view, a
stats item and the content of an inline view are a tree of primitives
(`Primitive` of `torchsnap-ui-kit`): a node is an object with the
primitive's name as its only key and its props as the value. Children
nest in the props, `children` of a `div` and `child` of an actionable,
a tabgroup, an overlay or an animate:

```json
{ "div": {
    "key": "clip-42",
    "layout": { "axis": "horizontal", "align": "center" },
    "children": [
      { "icon": { "icon": { "hero_icon": "clipboard" } } },
      { "text": { "text": "Hello world", "size": "base", "max_lines": 1 } }
    ]
} }
```

Props left out take their defaults; a prop without one, such as the
`child` of an actionable, is required. [The gadget UI
specification](../spec/gadget-ui.md) lists the primitives and their
props. The SDK writes the text; a gadget in another language writes it
by the serde types of `torchsnap-ui-kit` and `torchsnap-gadget-ui` (ADR
0050).

The host decodes strictly (ADR 0050, `gadgets/gadget-ui-host/src/decode.rs`).
Text that is not JSON, a wrong type, a number outside the width of its
field, a missing required field, a value outside a closed set and an
unknown primitive refuse the tree, and the gadget's console shows the
root, the path and the reason. A primitive also refuses a prop it does not
know; the row types ignore a field they do not know. Before it parses,
the host refuses text over 16 MiB (`Caps::json_bytes`) and text with
more objects or list elements than the node and list limits allow, and
the parser refuses nesting past 127 levels. The host then checks every
tree with one set of limits (`Caps::HOST`). A tree of primitives that
breaks a rule is refused, with the node's path and the reason; the host
repairs nothing in it. The rows of a search answer or a catalog are
checked the same way: a row that breaks a rule refuses the whole answer,
with the row's path.

### Rows

A row of a search answer or an entry of a catalog is an `item` inside a
tree whose root is `{"items": [...]}`. `items` is required. Each element is
`{"item": {...}, "score": 900}`, where `score` is optional, a `u32`, and ignored
in a catalog, where the host scores each entry. The key of an item is its id.

| Field of `item` | Type | |
|---|---|---|
| `key` | string | required |
| `title` | line | not blank |
| `subtitle` | line | |
| `title_highlights`, `subtitle_highlights` | list of `u32` | UTF-16 code unit offsets the launcher draws in bold; ignored in a catalog |
| `keywords` | list of lines | matched after the title in a catalog |
| `icon` | object | see [Icons](#icons) |
| `actions` | object | one object per filled slot, see [Actions](#actions) |

A line is a string that holds no control, bidi or invisible character
and is at most 256 graphemes long; a row whose text is none fails the
strict decode with its path. The host refuses the whole answer, with the
row's path, for a key that is blank, over 128 bytes or holds control
characters, a key an earlier row has, a blank title, an action whose
command is over 4 096 bytes or whose label is blank or no line, a
highlight offset outside its text, and more than 512 rows. The SDK's
builders clean and cut the texts they are given, leave out the
highlights outside their text and send the first 512 rows. The host
converts a valid item of a search answer into a `ScoredEntry` and one of
a catalog into a `CatalogEntry`
(`crates/torchsnap-gadget-services/src/host_api/commands/types.rs`).

### Inline views

The root of an inline view is an inline tree (`InlineTree` of
`torchsnap-ui-kit`): `{"key": ..., "title": ..., "score": ..., "actions":
{...}, "content": {...}}`. The `key` is 1 to 128 bytes, the `title` is not
blank, `score` is a `u32` that defaults to 0 and at most 1 000, `actions`
are those of an item, and `content` is a tree of primitives. The content
is display only: an actionable, a tabgroup, an overlay, a virtual list, a
virtual grid or a scrolling `div` in it refuses the view, and so does a
broken rule of the key, the title, the score or the actions. The host
converts a valid view into an `InlineOffer` with the gadget id, key,
title, score, actions and the content, and the picture icons, parsed
markdown and package images the content shows
(`crates/torchsnap-gadget-runtime/src/ui_tree.rs`).
The launcher draws the content in the kit's `card`, 56 to 140 points
high, which cuts the end of content that does not fit.

### Icons

An `icon` is an object with one entry: `hero_icon` (a Heroicons name),
`data_url` (an inline image), `asset_icon` (a path relative to the gadget
root, or a favicon reference the website-metadata service returned), `emoji`
(one emoji drawn as text) or `app_icon` (a platform application identifier,
such as a macOS bundle id), with the value as a string. The SDK's `Icon` has
the same five cases, and the host uses the kit's `Icon` itself. A favicon
reference is a `torchsnap-favicon://` URL or a path the host serves:
`website-metadata.cache-entry.favicon` is an `option<string>`, since
`torchsnap:host` may not use a `torchsnap:gadget` type (ADR 0026).
`app_icon` requires the `app-icons` permission in the manifest; the
host resolves it to an `asset_icon` pointing at the cached image, or
drops the icon if the application cannot be found or the permission is
missing (`resolve_entry_icon` in `crates/torchsnap-gadget-runtime/src/bindings.rs`).
`app_icon` never reaches the launcher as its own variant.

### Actions

The `actions` object of an item or an inline view holds one object per filled
slot, `{"command": ..., "label": ..., "destructive": ...}`, where `command` is
required, and the slot is `primary` (Enter, or a click on the entry), `secondary`
(Cmd+Enter), `copy` (Cmd+C), `reveal` (Cmd+Shift+R), `delete`
(Cmd+Backspace) or `open_settings` (Cmd+,). A command is a string of at most
4 KiB.

`command` is a gadget-defined value that says what running the
action does. The host stores it with the entry, never inspects it,
and hands it back unchanged as the `action` event of
`gadget-events.update` when the user runs the action. Its encoding is
up to the gadget. The Rust SDK encodes the gadget's `Msg` type as
JSON.

`label` is what the launcher shows. The `primary` and `secondary`
slots have no default label, so without one the launcher shows the
entry's title. For the other slots, a missing label shows the slot's
default label.

The slot alone decides how the user runs an action, and an empty slot
has no key and no footer hint. The same command may fill several slots.
Outside macOS, Ctrl takes the place of Cmd. The default labels are
"Copy", "Reveal in Finder", "Delete" and "Open settings", the same
English text on every platform. The launcher owns the default labels
(`action_label` in
`crates/torchsnap-app/src/shared/launcher_parts/slots.rs`).

The host keeps the actions as `Action<C>` and `EntryActions<C>`
(`crates/torchsnap-gadget-services/src/host_api/commands/types.rs`), generic over the command type.
The host holds commands as `String`. Native gadgets use their own
type through the typed `Search` trait, which encodes it to a
`String`. The launcher receives each action as `{ slot, label }` in
slot order, without the command.

## Catalog mode

A WASM gadget publishes its catalog with the imported, ungated
`catalog.publish(entries: tree)`: a tree `{"items": [...]}`, the whole list, which replaces the one published before; an
empty tree clears it (ADR 0046). The host validates the tree like the
rows of a search answer, keeps the entries per instance in a
`PublishedCatalog` and drops them when the gadget stops. A refused tree
leaves the previous entries in place and writes a `gadget.catalog` warn
record; it never traps the call. `publish` answers with a
`publish-outcome`: `accepted` (the host took the catalog) and `reason`
(why the host refused it, `none` when it took it).
Native gadgets return their entries from `entries()`; the host reads
every catalog as a shared slice, `Arc<[CatalogEntry]>`.

The host matches every entry with `ui::Matcher`: the title and each
keyword score on their own and the best wins, a keyword one point below
the same match on the title. When none holds every word of the query,
all of them joined score once more. A keyword hit is scored but not
highlighted.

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
}

record query-info {
  prefixes: list<string>,
}

record query-response {
  results: option<tree>,   // a tree {"items": [...]}
  inline: option<tree>,    // an InlineTree {"key", "title", "score", "actions", "content"}; needs the inline-view permission
  wake-gadget: bool,       // call gadget-events.update again
}
```

`results: none` means the gadget takes no part in the list: the host
sends no batch for it, and on a rerun the rows it sent before stay.
`some` with no items is an answer of no rows, which removes the rows it
sent before. `inline: none` takes the gadget's inline view back for the
query, on a rerun too. `wake-gadget` says that tasks `answer` started
were still ready when the call had to stop, or asked for effects that
leave with an update, so the host calls `gadget-events.update` again
(`lift_search_response` in `crates/torchsnap-gadget-runtime/src/bindings.rs`).

The bridge checks both trees (`convert_answer` in `crates/torchsnap-gadget-runtime/src/ui_tree.rs`)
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
receives neither the entry nor the slot. `LauncherPort::execute(entry,
slot, stamp)` names the entry (an `EntryRef`: the gadget's id and the
item id), the slot and the key press. The host looks up the entry of the
current search by that `EntryRef` and passes the command in that slot. If the entry is gone or the slot is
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
  select(select-target),      // a key, and the key path of its stop or none
  rerun-query,                // ask this gadget's query again
  report-problem(string),     // a failure Settings show on the gadget's card
  clear-problem,              // remove the problem the gadget reported
  extension(extension),
}
```

A call answers with one flat list of effects (`list<effect>`). The host
knows no `extension`, so it drops each one on its own and keeps the other
effects. The drops of one call are one warn record, with the count and the
first kind (`outcome_of` in `crates/torchsnap-gadget-runtime/src/bindings.rs`).

`GadgetHost::execute` holds the effects of a result action against the
result entry point (`apply_effects` in `crates/torchsnap-gadget-host/src/lib.rs`). It keeps
`dismiss`, `open-view` and the first `show-message` for the launcher,
runs `open-settings` itself and replaces it with `dismiss`, records a
`report-problem`, removes it on `clear-problem` and asks for a rerun on
`rerun-query`. The message goes when the launcher closes or opens a
view in the same answer. An action of an inline view takes the same path
(`execute_inline`). A shortcut honours `open-settings` and `open-view`,
`rerun-query`, `report-problem` and `clear-problem`. Every other effect
is dropped with one `gadget.effect` warn record per kind. The launcher
adapter turns the kept effects into its `PostAction`
(`convert_effects`): `dismiss` hides the launcher, and `open-view` opens
the gadget's view in the result list's place, or says
`<gadget>: this view is not available` for one the gadget does not list
(ADR 0005). A `show-message` is the action's failure: the launcher shows
`<entry title> failed: <text>` in its footer. The table of every entry
point is on the docs site,
[Effects](https://docs.torchsnap.app/development/interfaces/exports/#effects).

`view-request` carries `view`, `argument` and `query`; the
launcher opens the view with the argument and the query (ADR 0005).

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
`update-request { events }`. The host calls it once with no events
right after `query.describe`, for the effects of the start and the first
subscription list.

```wit
variant gadget-event {
  action(string),               // the command of an action on a result
  settings-action(string),      // the id of a settings page action item
  setting-changed(setting-change),
  shortcut(string),             // a shortcut id from [shortcuts]
  completed(u64),               // a request is done; read it with http.take, command.take or website-metadata.take-fetch
  tick(string),                 // the key of a timer that fired
  extension(extension),
}

record gadget-update {
  effects: list<effect>,             // in the order the gadget asked for them
  subscriptions: list<subscription>, // the gadget's subscriptions from now on
  wake: list<session-id>,
  wake-gadget: bool,                 // tasks are still ready: call update again
}
```

`wake` names sessions of this gadget whose tasks were woken in the call.
Tasks of the gadget itself are announced by `wake-gadget`, which also
says that gadget-scope tasks are still ready after the SDK's round bound.

`stats` answers a settings page `stats` item. The request holds
`item`, the item's `id`, and the answer is a display-only tree of
primitives. The SDK's `StatsReply` writes its rows as the kit's `facts`
laid out in rows, one fact a row.

### Subscriptions

```wit
record timer { key: string, interval-ms: u32, placement: timer-placement }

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
extension kinds are dropped with a warn record (`crates/torchsnap-gadget-runtime/src/timer_set.rs`).

### Open records

`extension { kind, args: list<extension-arg> }` carries a kind that a
typed case does not cover. An `extension-arg` is a `name` and a `value`
(`text`, `int`, `float`, `flag`, `texts`, `ints`, `floats`, `data`). No
record carries a property list: before 1.0, new data takes a typed field
of its own, and the records that may grow gain a `props` list in the
release that freezes the API (ADR 0026). The host drops an extension
subscription with a warn record; the SDK drops an extension event with a
warn record (`adapter.rs` `decode_event`).

Every error variant of the host package ends in `other(string)`, the case
for a failure no other case names.

## Views (`ui` export)

The `ui` export of `torchsnap-gadget.wit` carries a gadget's views (ADR
0005). `ui-host.notify` is its import.

```wit
describe: func() -> list<view-info>;
open: func(session: session-id, request: open-request) -> result<view-update, string>;
update: func(session: session-id, events: list<event>, state: host-state) -> result<view-update, string>;
close: func(session: session-id);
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
`view-request` that opened it, the launcher's `query`, a
`collection-state` for each collection the host wants an excerpt of
first; a collection left out starts at its first items with nothing
selected. `host-state` carries what
the host owns for the next tree:

| Field | Meaning |
|---|---|
| `resend` | The host refused the previous tree, so the next tree is sent even when it did not change, with every image it names. |
| `collections` | One `collection-state` per list or grid the host asks about, named by its `key-path`: the keys of its keyed ancestors and its own, joined by `/`, each with `%`, `/` and `#` written as `%25`, `%2F` and `%23`. |
| `collection-state.start`, `count` | The first item the host wants and how many from there, counted in items. Section headers are not counted. |
| `collection-state.selected` | The key of the selected item, if one is selected. |
| `collection-state.visible` | An `item-range` (`start`, `count`, counted in items) of the items the launcher shows now, which the SDK sends the images of first. `none` in an `open-request`, where the host has laid nothing out. |
| `images-missing` | Image keys whose bytes reached the host and were dropped there, which the SDK sends again. |

An `event` is `query-changed`, `selection-changed` (a `selection`: the
key path of the stop and the key of the selected actionable or row, or
`none`), `action` (the command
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

A view's `render` is a tree of primitives. The host reads it with
`Primitive::from_wire(&tree, Root::View, &Caps::HOST)` (`FromWire` of
`torchsnap-gadget-ui-host`, `primitive_check.rs`): the strict decode,
then the check's walk, then the kit's stop walk
(`torchsnap_ui_kit::stops`). Each refuses the whole tree with the node's
path and the reason, and nothing is repaired. The check's walk refuses a
tree that nests deeper or holds more nodes, children, items, sections or
images than the caps allow (2 000 nodes, 256 images); more than 512 KiB
in all its strings together (`Caps::tree_text_bytes`); a list or grid
higher than 2^24 points; a key that is blank, over 128 bytes, holds
control characters or is used by an earlier sibling; a value outside its
bounds (each primitive's `check`); an action whose command is over 4 KiB
or whose label is blank or not one line; an image key that could not
name an image; and a spin around anything but an icon. The stop walk
refuses the first placement it does not take, such as a list inside a
tabgroup, an overlay inside a row, an actionable below the root of a
row, a tabgroup or an actionable inside one of its own kind, a tabgroup
without an actionable, a second overlay, a second `div` marked
`scrolled_by_search_field` or a `div` with a `pressed` look outside every
actionable. It also refuses a tabgroup whose `initial` names none of its
members, and two tabgroups, scrolling `div`s, lists or grids under the
same key path.
The placeholder of a list or grid is display only, as an inline view's
content is.

From a checked tree the host builds a `ViewTree`
(`ViewTree::from_checked` in `crates/torchsnap-gadget-services/src/host_api/views/tree.rs`):
the tree, the actions of each actionable and the overlay's dismiss
command by the node's path, each markdown document parsed by its path,
the images and picture icons it shows, and its lists and grids in tree
order. The launcher runs an action from this table by the path the
renderer reports, not from the command in the tree it drew.

A node's path is its parent's path, a `/`, and the node's key, or `#` and
its position among its siblings for a node without one
(`torchsnap_ui_kit::path`). A row or cell of a list or grid takes its
index in the whole collection as its position. A list's or grid's key
path, which `collection-state` names it by, is the escaped keys of its
keyed ancestors and its own.

How a collection travels:

- A view's `view` returns every row of its lists and grids; the caller
  of `view` (the SDK for a WASM gadget, the host for a native one) cuts
  the finished tree with `torchsnap_gadget_ui::excerpt` before it is
  sent. Every list or grid is cut to the excerpt the host asked for at its
  key path, at most 512 items and 1 000 nodes.
- `total` is the number of items of the whole collection, always set, and
  `offset` the index of the first item the tree carries. An excerpt that
  ends past `total` refuses the tree, and so does one of more than 512
  rows or cells.
- `sections` names the sections, each with its `title` and the index
  (`first`) of its first item in the whole collection. Sections start in order, at most one per row, inside the
  whole, and a collection with sections needs a `section_height`.
- `placeholder` is the tree drawn for each item the tree does not carry.

An image names its pixels by `source`: `{"asset": path}` is a path
inside the gadget's package, `{"key": key}` names bytes the session sent
in a `view-update`'s `images`. A tree shows at most 256 images; a tree
with more is refused. An image's `alt` is `{"text": ...}` or
`"decorative"`. The host keeps the bytes of every key the trees from the
shown one to the newest name, 8 MiB per image and 32 MiB per session.

The effects of a view's calls are judged by the call: see
[What a view's calls may ask for](https://docs.torchsnap.app/development/gadget-ui/views/#what-a-views-calls-may-ask-for).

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
host did not start the request: `denied`, `invalid-argument`,
`busy`, `not-in-call` or `other`. After `completed(id)` arrived, `take`
returns the outcome once; `none` when it was taken already or the call
that delivered the event has returned. A gadget that imports `http`
without `[permissions.http]` origins, or `command` without a
`[[permissions.command]]` rule, is refused at load.

## Host wire types

The host augments scored entries with their source gadget and sends
them to a `ResultSink` (`crates/torchsnap-gadget-services/src/host_api/commands/types.rs`).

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
`cmp_sort_key`. The launcher sorts the merged batches by `score DESC,
source ASC, batch number ASC, index in the batch ASC` (see
[03-search-pipeline.md](03-search-pipeline.md#sort-comparator)).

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
this gadget (ADR 0008). `Inline` carries the inline view that wins, or
`None` when no gadget offers one; the first one of a search is
definitive, and the launcher keeps the previous search's view, marked
stale, until it arrives or `Done` does. `Note` is a line for the footer
about something the host refused, such as an inline view, naming the
gadget. `Refreshed` is a gadget's answer to its own `rerun-query`:
its entries replace the ones the launcher holds for that gadget
(ADR 0044). `Inline` is not serialized, since an inline view's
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
each with the item's `id`. A stats answer is a display-only tree of
primitives, which the settings page shows; the host checks every
gadget's, WASM or native, as `Root::Stats`, and a tree it refuses is the
item's error (`GadgetHost::stats` in
`crates/torchsnap-gadget-host/src/lib.rs`). The bridge reads the first `show-message` of an
action's answer as its failure, honours `rerun-query`, `report-problem`
and `clear-problem`, and drops the rest (`judge_settings_action` in
`crates/torchsnap-gadget-runtime/src/judge.rs`). A native gadget answers both in its own
`Gadget::stats` and `Gadget::settings_action` (see
[05-gadget-messaging.md](05-gadget-messaging.md)).

## Conversions

- Highlight positions: an item's `title_highlights` and
  `subtitle_highlights` are UTF-16 code unit offsets. The Rust host wraps them in a
  `Utf16Positions` newtype. The launcher keeps the offsets to the end:
  its result rows are the kit's list entry, which takes UTF-16 offsets.
- Type sync: the host Rust structs of rows, entries and inline views
  are built from the validated trees by hand (`crates/torchsnap-gadget-runtime/src/ui_tree.rs`,
  `crates/torchsnap-gadget-runtime/src/published_catalog.rs`).
