# Gadget Development Guide

This guide is the canonical reference for authoring Torchsnap gadgets. The
gadget system is built on the WebAssembly Component Model: gadgets are
sandboxed WASM components, written in Rust against a fixed WIT interface,
shipped as `.torchsnap` zip archives, and loaded at runtime by the host.

The single source of truth for the gadget contract is the WIT file at
`gadgets/gadget-sdk/wit/torchsnap-gadget.wit`. The Rust SDK
(`gadgets/gadget-sdk/`) generates bindings from it and layers
ergonomic helpers on top. When this guide and the WIT disagree, the
WIT wins.

The gadget API is at version 0.3.0: the WIT package
`torchsnap:gadget@0.3.0` and the Rust SDK crate `torchsnap-gadget-sdk`
share one version number. When either changes incompatibly, both move
to the same new version (ADR 0056, ADR 0078). Gadgets built against 0.2.0
need code changes and a rebuild: the `logging` interface changed and
the host keeps no compatibility layer (ADR 0084).

## Contents

- [Gadget model](#gadget-model)
- [Building a gadget from scratch](#building-a-gadget-from-scratch)
- [The four guest traits](#the-four-guest-traits)
- [Lifecycle and instance management](#lifecycle-and-instance-management)
- [Search: catalog vs query, prefix routing, response variants](#search-catalog-vs-query-prefix-routing-response-variants)
- [Actions and execute()](#actions-and-execute)
- [Messaging](#messaging)
- [Settings page](#settings-page)
- [Scheduled tasks](#scheduled-tasks)
- [Manifest (`manifest.toml`)](#manifest-manifesttoml)
- [Host APIs (WIT imports)](#host-apis-wit-imports)
- [Storage layout on disk](#storage-layout-on-disk)
- [Discovery, bundling, and distribution](#discovery-bundling-and-distribution)
- [Worked example: the `calculator` gadget](#worked-example-the-calculator-gadget)

---

## Gadget model

A Torchsnap gadget is a WASM **component** built for the
`wasm32-wasip2` target. It exports four interfaces (`lifecycle`,
`search`, `messaging`, `tasks`) and imports a fixed set of host
capabilities (logging, sql-storage, settings, http, …) defined in
the `world gadget` block of the WIT file
(`gadgets/gadget-sdk/wit/torchsnap-gadget.wit`).

The component is shipped inside a **`.torchsnap` zip archive**
containing:

- `manifest.toml` — gadget metadata, settings defaults, declared
  permissions, scheduled tasks, the settings page.
- `<id>_gadget.wasm` (or whatever path `manifest.toml`'s
  `gadget.wasm` field points at) — the compiled component.
- Optional asset files (SQL migration scripts, JSON seed data,
  bundled icon images).

At launcher startup the host scans three roots
(`<resource_dir>/gadgets/`, the `gadgets/` directory of the checkout
in debug builds, and `<app_data_dir>/gadgets/`), parses each
manifest, **compiles** every gadget's component, and stages it.
Components are **instantiated lazily on enable** — disabled gadgets
do not pay the per-instance memory cost (ADR 0033). Each enable
produces a fresh wasmtime `Store`; disable drops it.

There is **no `cargo-component`**. Gadget crates depend on the
`torchsnap-gadget-sdk` crate, which owns the
`wit_bindgen::generate!` invocation and re-exports the generated
trait surface. A plain `cargo build --release` from the
`gadgets/` workspace is all that is needed; the
`wasm32-wasip2` target is set as the workspace default via
`gadgets/.cargo/config.toml`.

---

## Building a gadget from scratch

The fastest path is to copy `gadgets/template/`. It is a
working, self-documenting starter that exercises every guest
export, the SQL store, scheduled tasks, settings, messaging,
and a settings page.

### Workspace layout

Every gadget lives under `gadgets/<id>/` and is a member of the
gadget virtual workspace declared in `gadgets/Cargo.toml`. To
add a new gadget:

1. Create `gadgets/<your-id>/` with `Cargo.toml`, `manifest.toml`,
   and `src/lib.rs`.
2. Add `<your-id>` to the `members` list in `gadgets/Cargo.toml`.
3. (Optional) Add `migrations/` if the gadget uses SQL storage.

### `Cargo.toml`

Gadget crates are `cdylib` libraries that depend on the SDK by
relative path. The release profile is shared at the workspace
level (`gadgets/Cargo.toml`, `[profile.release]`):

```toml
[package]
name = "mygadget-gadget"
version = "0.1.0"
edition = "2024"

[dependencies]
torchsnap-gadget-sdk = { path = "../gadget-sdk" }
serde = { version = "1", features = ["derive"] }
serde_json = "1"

[lib]
crate-type = ["cdylib"]
```

Add any third-party crates you need (`regex`,
`blake3`, `ulid`, etc.) — they are compiled into the WASM
component like any other dependency. The only constraint is that
they must build for `wasm32-wasip2` (no `mio`, no `tokio`, no
threads).

### `src/lib.rs` skeleton

Every gadget opens with a `define_gadget!` macro call and four
trait implementations. The traits take **no `self` receiver** —
`wasm32-wasip2` is single-threaded and the component holds its
state through `thread_local!` `Cell`s, `LazyLock`s, or static
`OnceCell`s.

```rust
use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;

struct MyGadget;
define_gadget!(MyGadget);

impl LifecycleGuest for MyGadget {
    fn enable() -> Result<(), String> {
        info!("gadget enabled");
        Ok(())
    }
    fn disable() {}
    fn on_setting_changed(_key: String, _value: String) {}
}

/// What this gadget's actions do. The SDK hands the value an
/// action carries back to `execute()` when the user runs it.
#[derive(Serialize, Deserialize)]
enum Command {
    OpenDocs,
}

impl Search for MyGadget {
    type Command = Command;

    fn search(_query: String, _matched_prefix: Option<String>) -> SearchResponse<Command> {
        SearchResponse::Nothing
    }

    fn execute(command: Command) -> Result<PostAction, String> {
        match command {
            Command::OpenDocs => {
                opener::open_url("https://example.com/docs")
                    .map_err(|e| format!("open URL: {e}"))?;
            }
        }
        Ok(PostAction::Dismiss)
    }
}

// Gadgets that don't use messaging or scheduled tasks still have
// to satisfy the WIT contract. The SDK provides one-line stubs.
impl_noop_messaging!(MyGadget);
impl_noop_tasks!(MyGadget);
```

`define_gadget!(MyGadget)` (`gadgets/gadget-sdk/src/lib.rs`)
expands to the `wit_bindgen`-generated `export!` macro, wiring
the type to every component-model FFI shim. `Search` has a default
`entries()` that returns no catalog entries, so a query-only gadget
leaves it out. `impl_noop_messaging!`
and `impl_noop_tasks!` provide the stub implementations of the
two exports a gadget almost always still has to declare even when
it does not use them.

### Building

From anywhere inside the gadget workspace:

```sh
cargo build --release -p mygadget-gadget
```

The `wasm32-wasip2` target is inherited from
`gadgets/.cargo/config.toml`. The output lands at
`gadgets/target/wasm32-wasip2/release/mygadget_gadget.wasm`. The
debug-build loader picks it up directly from your source
directory (see [Discovery](#discovery-bundling-and-distribution));
for shipping, the `just build-gadget` / `just package-gadget`
recipes assemble the `.torchsnap` archive. `just build-gadget` first
writes the gadget API of the WIT package into `manifest.toml` as `api`
(see [`[gadget]`](#gadget-required)).

---

## The four guest traits

Each of the four WIT exports has one trait a gadget implements. All
four come from `torchsnap_gadget_sdk::prelude`, so gadget code only
ever needs `use torchsnap_gadget_sdk::prelude::*;`:

| Trait              | WIT export      | Methods                                           |
|--------------------|-----------------|---------------------------------------------------|
| `Lifecycle`        | `lifecycle`     | `enable`, `disable`, `on_setting_changed`, `shortcut_pressed` (optional) |
| `Search`           | `search`        | `entries` (optional), `search`, `execute`; associated type `Command` |
| `Messaging`        | `messaging`     | `handle`; associated type `Request`               |
| `TasksGuest`       | `tasks`         | `run_task`                                        |

`TasksGuest` is the `wit_bindgen`-generated guest trait. `Lifecycle`,
`Search` and `Messaging` are typed layers the SDK puts in front of the
generated `LifecycleGuest`, `SearchGuest` and `MessagingGuest`. A
gadget without shortcuts leaves `shortcut_pressed` out, since the trait
has a default that answers with an error. A
blanket impl provides the generated trait for every type that
implements the typed one, and converts between the gadget's own types
and the JSON strings the WIT carries (see
[Actions and `execute()`](#actions-and-execute) and
[Messaging](#messaging)).

`LifecycleGuest`, `SearchGuest` and `MessagingGuest` are exported from
the crate root, not from the prelude. A gadget may implement one of them by hand
instead of the typed trait, using the generated entry and response
types from `torchsnap_gadget_sdk::wit_search`. A type cannot
implement both `Search` and `SearchGuest`: the two impls conflict and
the gadget does not compile (E0119). The same holds for `Lifecycle`
and `LifecycleGuest`. `impl_noop_messaging!` is such
a hand-written `MessagingGuest`.

All methods are **free associated functions on the implementing
type** (no `&self`). State is held in `thread_local!`,
`LazyLock`, or `OnceCell`.

---

## Lifecycle and instance management

ADR 0033 specifies the bridge model: the host **compiles**
every gadget's component once at launcher startup and caches the
resulting `wasmtime::Component`. **Instantiation** (linker setup,
`Store` creation, guest-side initial-state allocation) happens
lazily, on the first enable, and is repeated on every subsequent
re-enable after a disable.

### `enable()`

Called every time the gadget transitions from disabled to
enabled. Signature: `fn enable() -> Result<(), String>`. The host
has already created the per-gadget SQLite database file and applied
any declared migrations *before* this runs, so
`sql_storage::connection()` is immediately usable. Typical work:

- Read settings via `settings::get_or` / `get_or_else`.
- Seed in-memory caches from SQL, bundled assets, or HTTP.
- Update reactive state (`thread_local! { Cell<…> }`) from
  defaults to the user's configured values.

Returning `Err(string)` signals that initialization failed: the
host stops dispatching further calls to the gadget and does not
register its shortcuts. Settings show the gadget as failed to start,
with the error string as you wrote it, under its switch. The switch
stays on; the Retry button there calls `enable()` again (ADR 0063,
ADR 0064).

### `disable()`

Called when the user toggles the gadget off, and once on
application exit. The bridge drops the `Store` after this
returns, so any state held in linear memory is reclaimed
automatically — `disable()` only needs to flush anything
not already persisted (most gadgets do nothing).

### `on_setting_changed(key, value)`

Called when a setting under `gadgets.<gadget-id>.*` changes.
`value` is a JSON-encoded string, same encoding as
`settings::get`. Rapid same-key writes are coalesced by the
host's `CoalescingDispatcher` (ADR 0026) before this fires, so
each invocation already carries the latest value — no debouncing
needed on the gadget side.

---

## Search: catalog vs query, prefix routing, response variants

A gadget can serve any combination of three search modes:

| Mode          | Implements              | When to use                                      |
|---------------|-------------------------|--------------------------------------------------|
| Catalog       | `entries()`             | Static/semi-static lists; host fuzzy-matches.    |
| Query (always)| `search()`              | Dynamic results merged with all other gadgets.   |
| Query (prefix)| `search()` + manifest `prefixes` | Exclusive routing when the query starts with the prefix. |

### `entries()`

Returns a `Vec<CatalogEntry<Self::Command>>`. The host runs nucleo fuzzy
matching across `title` and `keywords` and merges the matches
with the rest of the active result list. Called on every
keystroke, so keep it fast and side-effect free.

```rust
fn entries() -> Vec<CatalogEntry<Command>> {
    vec![CatalogEntry {
        id: "my-action".into(),
        title: "My Action".into(),
        subtitle: Some("Does the thing".into()),
        icon: Some(EntryIcon::HeroIcon("bolt".into())),
        keywords: vec!["thing".into()],
        actions: Actions::new().primary("Run", Command::DoTheThing),
    }]
}
```

### `search(query, matched_prefix)`

Returns a `SearchResponse<Self::Command>` variant (the WIT's
`search-response`):

| Variant                 | Effect                                                         |
|-------------------------|----------------------------------------------------------------|
| `Nothing`               | Gadget contributes nothing this keystroke.                     |
| `Results(Vec<ScoredEntry<C>>)` | Pre-scored entries merged into the host's list.         |
| `CustomUi(ViewResponse<C>)`| Placeholder for a gadget view that replaces the result list. The launcher shows the `results` as rows and draws no view. |
| `InlineUi(ViewResponse<C>)`| Placeholder for a gadget view above the result list. The launcher shows the `results` as rows and draws no view. |

#### Placeholders the host ignores

`custom-ui`, `inline-ui`, `view` and `data` (`CustomUi`, `InlineUi` and
the `view` and `data` fields of `ViewResponse` in the SDK) are
placeholders. The host has no gadget views and ignores `view` and
`data` (ADR 0078). They may change when the gadget UI system is
designed, so a gadget should not depend on them. Return `Results`.

`ViewResponse { view, data, results }`:

- `view` and `data` are unused by the launcher. `data` is
  `Option<String>` carrying a JSON-encoded payload (the WIT has no
  opaque JSON type).
- `results` are the entries the launcher shows.

### Prefix routing (ADR 0012)

If `manifest.toml` declares `gadget.prefixes = ["="]`, the host
strips the matched prefix and routes the query **exclusively**
to that gadget. Other catalog gadgets and prefix-less query
gadgets are bypassed for the keystroke. The `matched_prefix`
parameter receives the prefix string when this fires (`Some("=")`),
and `None` otherwise.

Longest prefix wins when multiple gadgets register prefixes that
could both match.

### `ScoredEntry`

```rust
pub struct ScoredEntry<C> {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<EntryIcon>,
    pub score: u32,
    pub title_highlight_positions: Vec<u32>,    // UTF-16 code unit offsets
    pub subtitle_highlight_positions: Vec<u32>, // UTF-16 code unit offsets
    pub actions: Actions<C>,
}
```

`CatalogEntry<C>`, `ScoredEntry<C>`, `ViewResponse<C>` and
`SearchResponse<C>` are the SDK's own types, generic over the
gadget's command type. The WIT records they map to carry the
commands as strings.

The gadget is responsible for scoring and for computing the
highlight offsets that the launcher renders as bold characters
in the title/subtitle. Frecency bonuses are applied **by the
host** after `search()` returns — gadgets do not need to layer
them in themselves.

### `EntryIcon`

```rust
pub enum EntryIcon {
    HeroIcon(String),    // Heroicon outline name, e.g. "bolt"
    DataUrl(String),     // Inline base64 data URL (PNG, WebP, ICO, JPEG, GIF or SVG)
    AssetIcon(String),   // Gadget-relative path to a bundled asset
    Emoji(String),       // Single Unicode emoji
    AppIcon(String),     // Installed application's own icon
}
```

`DataUrl` and `AssetIcon` follow the limits of the manifest icon: a PNG,
WebP, ICO, JPEG, GIF or SVG image of at most 1 MiB, and at most 1024
pixels a side for the pixel formats. Anything else,
a missing file and an `AssetIcon` path that is absolute or leaves the
gadget archive show the default icon, and the app logs why.
An SVG image is rebuilt from a subset of SVG before it is drawn, and an
SVG outside the subset shows the default icon. The subset:

- Elements: `svg` (the root only), `g`, `defs`, `path`, `rect`, `circle`,
  `ellipse`, `line`, `polyline`, `polygon`, `linearGradient`,
  `radialGradient` and `stop`. `title`, `desc`, `metadata` and elements
  outside the SVG namespace (`inkscape:`, `sodipodi:`) are left out.
- Attributes: the presentation attributes (`fill`, `stroke`, `opacity`,
  `stroke-width` and the like), the geometry of the shapes (`d`, `points`,
  `x`, `cx`, `r`, `transform`, `viewBox` and the like) and the gradient
  attributes. A `style` attribute may hold presentation properties. `class`,
  `role`, `aria-*`, `data-*`, `clip-rule`, `enable-background`, `font-*` and
  other attributes that change nothing here are ignored. Any other
  attribute (`mask`, `clip-path`, `filter`, `marker-*`, a dash pattern other
  than `none`) refuses the icon.
- References: `fill` and `stroke` may be `url(#id)` (spaces around it are
  allowed, a quote, a fallback colour or any other text is not), naming a
  gradient of the same file; a gradient may take its stops from
  another through `href="#id"`, at most 8 links deep. Gradient ids must be
  unique.
- Refused: a `<style>` element (so `class` rules, which Illustrator writes by
  default, show the default icon), `use`, `symbol`, `mask`, `clipPath`,
  `pattern`, `filter`, `marker`, `image`, `text`, `foreignObject`, `switch`,
  an entity declaration, and compressed (`.svgz`) files.
- The root: a `viewBox` of exactly four plain numbers (no units), or a `width`
  and a `height` that are both plain numbers or `px` lengths when there is no
  `viewBox`; anything else, or a box with a side under 0.000001, refuses the icon. `preserveAspectRatio` is
  ignored; the picture is stretched to the square it is drawn in.
- Strokes: a `stroke-width` (also one inherited from a group) is bounded where
  a shape uses it, and a `stroke-miterlimit` above 10 refuses the icon.
- Numbers: a length or coordinate (after its unit is converted to user units)
  is at most 100000, and at most as far as 500000 pixels reach at the rendered
  scale of the root's `viewBox` (976 units for a `viewBox` of 1 by 1, 62500
  for 64 by 64); the numbers of one `d` or `points` value are bounded
  together, and so are scales and shifts that `transform` attributes stack up.
  A `transform` may use `translate`, `scale`, `rotate` and `matrix`, not a
  skew.
- Limits: 5000 elements, 1 MiB of attribute values, 64 levels of elements,
  64 stops per gradient, 256 elements with an `opacity` other than 1 (8 on
  one chain of ancestors), 16384 tokens in `d` and `points` together, and
  at most 65536 for shapes times two times the largest stop count.

An SVG icon is drawn at most 512 pixels square. The favicon
URLs `website-metadata` returns (`torchsnap-favicon://localhost/...`)
are valid as an `AssetIcon` only as returned: a URL with that scheme
that the host did not issue loses its icon.

`AppIcon` carries a platform-native application identifier (a
bundle identifier on macOS, e.g. `com.if.Amphetamine`) and the
launcher renders that application's actual icon. It requires the
`icon-cache` permission (`[permissions] icon-cache = true` in
`manifest.toml`). If the application cannot be found, the entry is
shown without an icon.

---

## Actions and `execute()`

### Commands

Every action carries a **command**: a value of the gadget's own
`Command` type that says what running the action does. A command
holds whatever `execute()` needs. The bangs gadget, for example,
puts the resolved search URL into `Command::OpenUrl(url)`.

```rust
#[derive(Serialize, Deserialize)]
enum Command {
    OpenUrl(String),
    CopyUrl(String),
}

impl Search for BangsPlugin {
    type Command = Command;

    // search() builds each entry's actions from these commands.

    fn execute(command: Command) -> Result<PostAction, String> {
        match command {
            Command::OpenUrl(url) => {
                opener::open_url(&url).map_err(|e| format!("open URL: {e}"))?;
            }
            Command::CopyUrl(url) => {
                clipboard::write_text(&url).map_err(|e| format!("copy URL to clipboard: {e}"))?;
            }
        }
        Ok(PostAction::Dismiss)
    }
}
```

`Command` must implement `Serialize` and `DeserializeOwned`. The
WIT carries a command as an opaque `string`. The SDK encodes the
command to JSON when entries leave the gadget, and the host stores
it with the entry without inspecting it. When the user runs an
action, the host passes that string back to the WIT `execute`, and
the SDK decodes it before calling `Search::execute`. `execute()`
receives only the command of the triggered action, not the entry id
and not the slot. Commands never reach the launcher.

The SDK handles two failures itself:

- A command that fails to encode in `search()` or `entries()` drops
  its whole entry, and the SDK logs a warning.
- A command that fails to decode in `execute()` returns
  `Err("command decode: …")` without calling `Search::execute`.

A gadget in another language, or one that implements `SearchGuest`
by hand, chooses its own encoding for the command string.

### Slots

An entry's actions are an `Actions<C>`: one optional field per
slot. The slot alone decides the key that runs the action. An empty
slot has no key and no footer hint.

| Slot            | Key                          | Label when `None`   |
|-----------------|------------------------------|---------------------|
| `primary`       | Enter, or a click on the row | the entry's title   |
| `secondary`     | Cmd+Enter                    | the entry's title   |
| `copy`          | Cmd+C                        | "Copy"              |
| `reveal`        | Cmd+Shift+R                  | "Reveal in Finder"  |
| `delete`        | Cmd+Backspace                | "Delete"            |
| `open_settings` | Cmd+,                        | "Open settings"     |

Outside macOS, Ctrl takes the place of Cmd. The default labels are
the same English text on every platform. `primary` and `secondary`
have no default label because their meaning differs per gadget, so
always give them one.

Each action is an `Action<C> { label: Option<String>, command: C }`.
`Action::new(command)` leaves the label to the slot default,
`Action::labeled(label, command)` sets it. Build the slots with the
builder methods, which take a label for `primary` and `secondary`
and an `Action` for the other slots:

```rust
/// A network entry's actions: Enter joins or leaves (`label` says
/// which), Cmd+C copies the id, Cmd+Backspace forgets the network.
fn network_actions(network_id: &str, label: &str) -> Actions<Command> {
    Actions::new()
        .primary(label, Command::Toggle(network_id.to_string()))
        .copy(Action::labeled("Copy network id", Command::CopyId(network_id.to_string())))
        .delete(Action::labeled("Forget", Command::Forget(network_id.to_string())))
}
```

A second builder call for the same slot replaces the first.
`Actions` also has public fields and `Default`, so a struct literal
with `..Default::default()` works too. In a struct literal, filling
a slot twice does not compile. `Actions::iter()` yields the filled
slots as `(Slot, &Action<C>)` in the order of the table above.

The same command may fill several slots. The calculator's history
rows put one `Command::Copy { .. }` into both `primary` and `copy`,
so Enter and Cmd+C both copy the result.

### `execute()` and `PostAction`

`Search::execute` returns `Result<PostAction, String>`:

```rust
pub enum PostAction { Nothing, Dismiss, KeepOpen, OpenSettings }
```

`OpenSettings` hides the launcher and opens the Settings window on
this gadget's section, or on the Gadgets page when the gadget has no
settings section of its own. ZeroTier's "token not configured"
entry uses it: its `primary` action, labeled "Open settings", carries
`Command::OpenSettings`, and `execute()` answers that command with
`PostAction::OpenSettings`.

There is no `ShowCustomUI` variant for a WASM gadget.

Returning `Err(string)` makes the host's execute call fail with
`gadget execute() returned error: <string>`. The launcher stays open
and shows `<entry title> failed: <message>` in its footer until the
user's next key press, action, query or selection change (ADR 0062).

On the host side, the launcher calls `LauncherPort::execute` with the
entry's source gadget, its id and the slot. The host records the
selection for frecency, looks up the entry from the current search
by `(source, id)`, and passes the command in that slot to the
gadget. If the entry is not in the current search or the slot is
empty, the host logs it and returns `PostAction::Nothing` without
calling the gadget.

---

## Messaging

The WIT `messaging::handle-message` export is the single entry
point the host calls when it needs backend work from a gadget. The
messages a settings page sends arrive here, with names starting with
`settings_`. The press of a `[shortcuts]` entry has an export of its
own (see [`[shortcuts]`](#shortcuts)).

Implement the SDK's `Messaging` trait with one `Request` enum that
lists every method the host may call. The SDK decodes each call
into that enum before `handle` runs:

```rust
/// Every message the calculator answers.
#[derive(Deserialize)]
#[serde(tag = "method", content = "payload", rename_all = "snake_case")]
enum Request {
    /// Copy a result to the clipboard and record it in the history.
    Copy(CopyPayload),
    /// Entry count and database size for the settings page.
    SettingsStats,
    /// Wipe the history table.
    SettingsClearHistory,
}

impl Messaging for CalculatorPlugin {
    type Request = Request;

    fn handle(request: Request) -> Result<serde_json::Value, String> {
        match request {
            Request::Copy(payload) => copy_method(payload),
            Request::SettingsStats => {
                history_entry_count().map(|count| settings_stats_reply(count).into())
            }
            Request::SettingsClearHistory => {
                clear_history().map(|()| ActionReply::done().into())
            }
        }
    }
}
```

The SDK deserializes `Request` from
`{"method": <method>, "payload": <payload>}`. With
`#[serde(tag = "method", content = "payload")]`, the method name
selects the variant and the payload fills the variant's fields.
`rename_all` makes the variant names match the method names the
host sends: `settings_clear_history` reaches
`Request::SettingsClearHistory`. Methods without arguments are unit
variants. The host sends `{}` for them, and the SDK accepts that
payload for a unit variant.

The SDK rejects an unknown method, a payload that does not fit its
variant, or a payload that is not JSON before gadget code runs.
`handle` returns the JSON value that answers the call, and
`Err(string)` fails it. `messaging::decode_request::<Request>(method,
payload)` runs the same decoding, so gadget tests can check their
request enum against the payloads the host sends.

A gadget can still implement the generated `MessagingGuest` from the
crate root by hand. `torchsnap_gadget_sdk::messaging::parse_payload`
and `to_response` cover the JSON for such an impl. Neither is in the
prelude.

**WASM gadgets cannot stream.** The export is strictly request /
response. See ADR 0030 for the rationale and the future
`messaging-stream` sub-interface that would lift the restriction.

---

## Settings page

A gadget with settings declares a page in `manifest.toml`, and the
host draws it (ADR 0077). The page is a list of sections, each with
items. Each item that stores a value names a key of `[settings]`; the
key's default decides the value type. A manifest whose page names an
undeclared key, uses an unknown field or has an empty section fails to
parse, with a message naming the section and the item.

```toml
[settings]
greeting = "Hello from Template!"
verbose  = false

[[settings-page.section]]
title = "Greeting"                      # optional
[[settings-page.section.item]]
type = "text"
key = "greeting"
label = "Greeting"
description = "Logged when the gadget is enabled"
[[settings-page.section.item]]
type = "toggle"
key = "verbose"
label = "Verbose logging"

[[settings-page.section]]
title = "Statistics"
[[settings-page.section.item]]
type = "stats"
message = "settings_stats"
refresh = true
```

Item types and their fields (`label` and `description` are text
shown with the item). `toggle`, `slider`, `number`, `text`, `choice`
and `action` also take `enabled-when`:

| `type` | Fields |
|---|---|
| `toggle` | `key`, `label`, `description` |
| `slider` | `key`, `label`, `description`, `min`, `max`, `step` (default 1), `format = { unit, plural, labels }` |
| `number` | `key`, `label`, `description`, `min`, `max` |
| `text` | `key`, `label`, `description`, `placeholder`, `secret` (masks the value) |
| `choice` | `key`, `label`, `description`, `options = [{ value, label }]` |
| `shortcut` | `shortcut` (the id of a `[shortcuts]` entry), `label`, `description` |
| `stats` | `label`, `message`, `refresh` (shows a button that loads the rows again) |
| `action` | `label`, `description`, `message`, `button` (the caption of the button, "Run" when omitted), `style` (`normal` or `destructive`), `confirm` (a question asked before the action runs) |
| `note` | `text`, `link = { label, url }` (`http` or `https`) |

`enabled-when` is one table or an array of tables. Each table has a
`key` and exactly one of `is` and `is-not`, with a boolean, number or
string. The item is enabled only while all conditions hold:

```toml
enabled-when = { key = "historyEnabled", is = true }
```

A slider or number whose default is a TOML integer stores integers.

#### Rules the host checks

A manifest that breaks one of these fails to parse. The message names the
section and the item, for example `section 2 "History", item 1 (slider
"retentionDays")`, and reports the first problem found.

- A page has at least one section, and a section at least one item. A
  `title` that is given is not empty.
- Every table is strict. A field the item type does not have is an error,
  and so is an unknown item `type`, which rejects the whole manifest
  instead of dropping the item.
- `label`, `description`, `placeholder`, `confirm`, `button` and the other texts of
  an item are not empty (blank counts as empty) when given.
- Each key belongs to one item. Two items on the same key fail.
- `toggle`: the key's default is a boolean. `text`: the default is a
  string.
- `slider`: `min` and `max` are finite and `min` is less than `max`.
  `step` is finite and greater than 0. The default lies between `min` and
  `max`. With an integer default, `min`, `max` and `step` are whole
  numbers. In `format`, `unit` and `plural` are not empty. Each key of
  `labels` is a number between `min` and `max`, and its text is not
  empty.
- `number`: `min` and `max` are optional and finite, `min` is not greater
  than `max`, and the default lies within them. With an integer default,
  they are whole numbers.
- `choice`: at least two options, each with a non-empty `value` and
  `label`, no value twice, and the key's default is one of the values.
- `shortcut`: the `shortcut` id is declared in `[shortcuts]`. Without a
  `label` the item takes the shortcut's label.
- `enabled-when`: the `key` is declared in `[settings]`, the table has
  exactly one of `is` and `is-not`, the value is a boolean, number or
  string, and its type is the type of the key's default. An array holds at
  least one table.
- `note`: `text` is not empty. A `link` has a label that is not empty and
  an `http` or `https` URL with a host.
- `stats` and `action`: `message` starts with `settings_` and has at
  least one more character. The check is case-sensitive, so `stats`,
  `settings_` and `Settings_stats` fail.

`stats` and `action` items name a message of the gadget. The name
starts with `settings_` and the gadget answers it through
[Messaging](#messaging). A `stats` message answers
`{"rows": [{"label": "...", "value": "..."}]}`, an `action` message
`{}` or `{"message": "..."}`. The SDK writes these shapes: `StatsReply::new().row(label, value)`
collects the rows and `ActionReply::done()` or `ActionReply::message(text)`
answers an action. Both convert into the `serde_json::Value` that `handle`
returns, and the prelude exports them. `Err(string)` shows as the item's error.
A gadget has 10 seconds to answer a settings page message. After that the
call fails with "The gadget did not answer in time".

#### When a change is written

An edit in the page shows at once. The host writes it to the settings
file after 150 ms in which no setting changed. Changes in that time share
one write, and a setting that changed several times, such as a slider
being dragged, is written once with its last value. The write also starts
when a window closes, and a quit writes what is still waiting before the
app exits. The gadget's `on_setting_changed` runs after the write.

The settings page is the only gadget UI the host draws. The
`[frontend]`, `[frontend.views]`, `[frontend.inline-views]` and
`[frontend.settings]` tables still parse and are ignored; delete them.

---

## Scheduled tasks

WASM has no thread support, so gadgets cannot run their own
timers. Instead, declare `[[tasks]]` entries in `manifest.toml`
and implement `TasksGuest::run_task` to dispatch by `task_id`:

```toml
[[tasks]]
id = "retention-cleanup"
schedule = "*/30 * * * *"
```

```rust
impl TasksGuest for MyGadget {
    fn run_task(task_id: String) -> Result<(), String> {
        match task_id.as_str() {
            "retention-cleanup" => {
                let db = sql_storage::connection();
                db.execute(
                    "DELETE FROM history WHERE created_at < datetime('now', '-30 days')",
                    &[],
                ).map_err(|e| format!("delete: {e}"))?;
                Ok(())
            }
            other => Err(format!("unknown task: {other}")),
        }
    }
}
```

`schedule` is a 5-field POSIX cron expression
(`minute hour day month weekday`); sub-minute scheduling is not
supported. The host runs a per-gadget tokio scheduler that walks
every entry, sleeps until the earliest next fire, and invokes
`run-task` on the configured cadence (ADR 0032).

Semantics:

- **First fire is at the next cron match.** No automatic
  immediate fire on enable. Gadgets that want startup work
  should do it in `enable()`.
- **Failures are logged, not fatal.** Returning `Err(string)`
  is logged at error level and does not auto-disable the
  gadget.
- **Missed fires across launcher restarts are not made up.**
- **Sequential execution.** Two tasks scheduled at the same
  instant run back-to-back in manifest order; the wasmtime
  store mutex serializes every guest call.
- **Gadgets without `[[tasks]]` pay zero cost** — the host
  never spawns the scheduler loop. `impl_noop_tasks!(MyGadget);`
  is enough to satisfy the WIT contract.

---

## Manifest (`manifest.toml`)

The full schema is in the `crates/torchsnap-core/src/wasm/manifest/` module
directory (`mod.rs`, `settings_page.rs`, `permissions/*.rs`,
`storage.rs`, `tasks.rs`, `paths.rs`). Every table is documented
inline there.

### `[gadget]` (required)

```toml
[gadget]
id          = "mygadget"            # lowercase a-z 0-9 hyphens; no leading/trailing -
name        = "My Gadget"
description = "Short one-liner"
version     = "0.1.0"
wasm        = "mygadget_gadget.wasm" # gadget-relative path to the component
icon        = "heroicons:bolt"       # or "emoji:🧮", a data URL, or a gadget-relative path to a WebP image
prefixes    = ["="]                  # optional — exclusive query routing
api         = "0.3"                  # optional — written by `just build-gadget`
```

`api` is the gadget API the component was built for: `major.minor` of
the WIT package `torchsnap:gadget`. The host compares it with its own
when the gadget is enabled and when an install is reviewed. A gadget
built for another API does not start. Settings show the gadget as failed
to start with "<Gadget> was made for an older version of Torchsnap.
Install an updated version of the gadget.", and the install review
refuses it with the same sentence. A gadget built for a newer API than
the host's reads "<Gadget> needs a newer version of Torchsnap. Update
Torchsnap." The log gets a warn record for the gadget's developer with
the versions: "built for gadget API 0.2, this Torchsnap needs 0.3,
rebuild the gadget against the current SDK". Without `api` the host
reads the version from the linker error of a component that imports
`torchsnap:gadget/...@0.1.0`, for example, and shows the same message.
`just build-gadget` writes the value of the WIT package into
`manifest.toml` before it packs the archive. A value that is not
`major.minor` fails the manifest load.

An `icon` is one of four forms: `heroicons:<name>`, `emoji:<character>`
(the character is drawn as text), a `data:image/<type>` URL, or a path to an image file. It shows in the settings sidebar and on
the Gadgets page. A data URL carries the image itself, base64 or percent
encoded, and a URL longer than the base64 form of a 1 MiB file keeps the
default icon. The path is relative to the gadget root and names a file
inside the gadget archive. The app decodes PNG, WebP, ICO, JPEG, GIF (first frame) and SVG, and
WebP is the format the manifest names. It scales the picture to a
square, so a picture that is not square is stretched. A file larger than 1 MiB, a
picture with a side longer than 1024 pixels, a missing file and a file
that is none of these formats keep the default icon. An SVG is rebuilt from a subset first, listed at `EntryIcon`. The image is
read and decoded off the main thread, and the default icon shows until it
is ready.

`id` validation is enforced by `validate_gadget_id` in
`crates/torchsnap-core/src/wasm/manifest/mod.rs`; the same string becomes the
SQL namespace, settings prefix, frecency scope, data directory
name.

### `[settings]`

Default values applied to the settings store on first load.
Existing user values are never overwritten. Values are arbitrary
JSON-compatible scalars / structures.

```toml
[settings]
heuristicEnabled = true
retentionDays    = 30
```

### `[storage.sql]`

Per-gadget SQLite database. The host creates the database file
and applies migrations *before* the guest's `enable()` runs.

```toml
[storage.sql]
migrations = [
    "migrations/001_init.sql",
    "migrations/002_add_index.sql",
]
```

Each path is gadget-relative. Files are plain SQL — diffable,
shareable with unit tests via `include_str!`, and `query_one` /
`query_all` helpers in the SDK consume the host's response rows.
Migrations follow the same rules as the gadget's other SQL (see
"What gadget SQL can reach" under `sql_storage`); a migration
that the host refuses fails the gadget's enable.

### `[[tasks]]`

Repeat-table form for scheduled background tasks. Fields:

- `id` — must be unique within the manifest; passed back to
  `run_task`.
- `schedule` — 5-field POSIX cron expression.

### `[settings-page]`

The settings page, described in [Settings page](#settings-page).

### `[frontend]` (ignored)

`[frontend]`, `[frontend.views]`, `[frontend.inline-views]` and
`[frontend.settings]` parse and have no effect: the host reads none of
the files they name and checks none of their paths (ADR 0078). Delete
them.

### `[permissions]`

Capability opt-ins. **Deny by default**: a permission table that
is omitted entirely means the gadget has no access to that
interface. Detail tables:

```toml
[permissions]
website-metadata = true              # opt into the website metadata cache

[permissions.opener]
schemes      = ["https", "http"]     # for opener::open_url
open-path    = true                  # for opener::open_path
reveal-path  = true                  # for opener::reveal_path

[permissions.http]
origins = ["https://api.example.com"]   # or ["*"] for trust-all

[permissions.filesystem]
read = [
    "${xdg-config}/myapp/config.toml",
    "/var/lib/myapp/data/*.json",
]

[[permissions.command]]
binary = "git"
argv   = [
    { kind = "literal", value = "log" },
    { kind = "rest",    constraint = { kind = "any-string" } },
]
cwd    = "${home}/projects"
```

The argv-constraint vocabulary (`literal`, `enum`, `glob`,
`regex`, `path-under`, `any-string`, `rest`) is documented on the
`ArgvConstraint` enum in
`crates/torchsnap-core/src/wasm/manifest/permissions/command.rs` and ADR 0040.
`binary` is an absolute path or a bare program name; a relative
path such as `bin/tool` is rejected. `cwd` is the root of the
working directories a call may use (see the `command` section
below); it starts with `/` or a variable and contains no `..`.
`${gadget-data}`,
`${gadget-archive}`, `${home}`, `${xdg-config}`, `${xdg-data}`
substitution applies in both `[permissions.filesystem] read` patterns
and `[[permissions.command]]` `path-under` roots / per-rule
`cwd`.

### `[shortcuts]`

A table of shortcut ids to `{ label, default }`. The combo lives under
the settings key `shortcut.<id>`, which a `shortcut` item of the
settings page edits. When the user presses the combo, the host calls
the gadget's `lifecycle::shortcut-pressed` with the shortcut id. In the
SDK, implement `Lifecycle::shortcut_pressed(id) -> Result<PostAction, String>`.
`PostAction::OpenSettings` opens the gadget's section in Settings, as
it does after `execute()`. `Nothing`, `Dismiss` and `KeepOpen` do
nothing, since a press has no open launcher to change. An `Err` is
logged as an error record.

`default` is an accelerator, such as `CmdOrCtrl+Shift+V`. The host parses
it with the `global-hotkey` crate's `HotKey` parser:

- Parts are separated by `+`. The modifiers come first, in any order, and
  one key comes last. A key alone, such as `F5`, is valid. A modifier
  after the key, a second key and an empty part (`Ctrl++V`) are errors.
- Names are not case-sensitive. The modifiers are `Alt` or `Option`,
  `Ctrl` or `Control`, `Cmd`, `Command` or `Super`, `Shift`, and
  `CmdOrCtrl`, `CommandOrCtrl`, `CmdOrControl` or `CommandOrControl`,
  which is Command on macOS.
- The key is a letter `A` to `Z`, a digit `0` to `9`, `F1` to `F24`, or a
  name such as `Space`, `Enter`, `Tab`, `Escape`, `Backspace`, `Delete`,
  `Home`, `End`, `PageUp`, `PageDown`, `Up`, `Down`, `Left`, `Right`,
  `Minus`, `Equal`, `Comma`, `Period`, `Slash`, `Semicolon`, `Quote`,
  `Backquote`, `BracketLeft`, `BracketRight` or `Backslash`. Several
  punctuation keys also take their character (`-`, `,`, `.`).
  `Numpad0` to `Numpad9` and the media and volume keys have names too;
  the parser's key list is the full set.

A combo that does not parse is not registered, and the Settings row of
the shortcut shows the problem. Two shortcuts with the same combo cannot
both be registered. The launcher's shortcut is registered first and the
gadgets follow in their registration order, so the first one keeps the
combo and the Settings row of the other names the holder.

### Path-safety rules

Every gadget-relative path the manifest references (`wasm`,
asset `icon`, every migration path) must satisfy `validate_gadget_path`:

- No `..` segments.
- No leading `/`.
- No backslashes.
- No Windows drive letters.
- No NUL bytes.

A manifest that violates any of these fails to parse and the
gadget never loads.

---

## Host APIs (WIT imports)

The `world gadget` block in `torchsnap-gadget.wit` imports
fourteen interfaces: `logging`, `clipboard`, `sql-storage`,
`frecency`, `settings`, `opener`, `http`, `filesystem`, `assets`,
`command`, `platform`, `path-resolver`, `types`, and
`website-metadata`. It exports four: `lifecycle`, `search`,
`messaging`, `tasks`. `messaging` is a guest export, not an
import, so it does not appear in the import list above.

The SDK re-exports each import flat under
`torchsnap_gadget_sdk::prelude::*`. Most keep the WIT interface's
name (`clipboard`, `frecency`, `opener`, `http`, `filesystem`,
`assets`, `command`, `platform`); `sql-storage` becomes
`sql_storage` and `path-resolver` becomes `path_resolver`.
`logging`, `settings`, `command`, and `website_metadata` also
resolve to those same flat names, but each points at the SDK's own
wrapper module rather than the raw WIT bindings; the raw bindings
stay reachable under a `_host` alias (`logging_host`,
`settings_host`, `command_host`, `website_metadata_host`) for
callers that need the unwrapped surface. `types` has no
gadget-facing module of its own. Its `entry-icon` and
`entry-actions` shapes surface through the SDK's own `EntryIcon`,
`Action`, and `Actions` types instead.

### `logging`

The host takes records by level: every level while the user has the
developer console on, and in a release build the levels of its log file:
warn and error unless the user chose a more verbose level. The file line of a record carries its message, its `key = value`
pairs and its duration as written, with URL queries and credentials
removed, and users attach that file to bug reports: keep a value the user
typed out of warn and error records, or give it the key `query`, whose
value the file writes as `<hidden>`. `logging::enabled(level)` says whether
a record of that level is taken. The SDK's macros ask it with their own level first and format
nothing when it is false, so a gadget can log freely.

`trace!`, `debug!`, `info!`, `warn!` and `error!` take typed
`key = value` pairs, a semicolon and a format string, and the prelude
brings them in:

```rust
info!("Enabled with {} petnames", names.len());
warn!(url = url, status = 503; "Fetch failed, keeping the cached list");
```

Field values are integers, floats, `bool`, `Duration`, `&str` and
`String`. An unsigned integer above `i64::MAX` is written as text.
Anything else goes through `Display` with `logging::display(&value)`.

Something that takes time is an operation. It writes one record when it
ends, with the time it took and its fields:

```rust
let names = logging::op("Generated petnames")
    .field("count", 50_000)
    .run(|| Ok::<_, String>(generate_petnames(50_000)))?;
```

`finish()` writes an Info record, `fail(&error)` an Error record, and
an operation dropped by an early `return` a Warn record. A panic traps
the component and the host writes the record for it.

A gadget passes no ids. The host adds the gadget's id, marks the record
as written by the gadget, and links it to the host call that is running
the gadget (enable, a search, a task, a message), so the console can
show everything one call wrote. There are no spans and no handles to
carry around: `log_info!`, its siblings, `span_start` and `span_end`
are gone in 0.3.0.

### `clipboard`

Single operation:
`clipboard::write_text(text) -> Result<(), ClipboardError>`. The
`ClipboardError` variant is `BackendFailure(String)`: the host
clipboard backend reported a failure. Read access is intentionally
not exposed: sandboxed gadgets must not be able to slurp arbitrary
host clipboard contents (see the doc comment on `interface
clipboard` in `torchsnap-gadget.wit`).

### `sql_storage` (WIT `sql-storage`): per-gadget SQLite

Available only when the manifest declares `[storage.sql]`.
`sql_storage::connection()` is **infallible** for gadgets that
opted in (the host has already initialized the database). The
SDK's `sql_storage::query_one` / `sql_storage::query_all` collect
rows into a typed `Row` newtype with `integer` / `text` / `real` /
`blob` / `is_null` accessors. `From` impls on `SqlValue` cover the
common parameter types:

```rust
use torchsnap_gadget_sdk::sql_storage::{query_all, SqlValue};

let db = sql_storage::connection();
db.execute(
    "INSERT INTO history (expression, result) VALUES (?, ?)",
    &[SqlValue::from(expr), SqlValue::from(result)],
).map_err(|e| format!("insert: {e}"))?;

let rows = query_all(&db, "SELECT id, expression FROM history ORDER BY id DESC LIMIT 50", &[])?;
for row in &rows {
    if let (Some(id), Some(expr)) = (row.integer(0), row.text(1)) {
        torchsnap_gadget_sdk::log_info!("history row", "id" => id, "expr" => expr);
    }
}
```

The WIT `sql-value` variant deliberately omits the host's
internal `List` variant — gadgets build their own `IN (?, ?, ?)`
clauses (one `?` per element) before calling `query` / `execute`.
Transactions are not currently exposed; raise the API gap if a
gadget needs them.

#### What gadget SQL can reach

A gadget's SQL, its migrations included, reaches its own
database file and no other. The host refuses the statements
below: `execute` / `query` return an error and the statement
does not run. The connection, an open transaction included,
keeps working.

- `ATTACH DATABASE` and `DETACH DATABASE` fail with
  `not authorized`, whether the file name is a literal, a bound
  parameter or an expression.
- `VACUUM INTO` fails, since it writes the copy through an
  attached database. Plain `VACUUM` attaches a temporary database
  the same way and fails too: gadget databases cannot be
  vacuumed. SQLite reuses the pages that deleted rows free for
  later writes, but the file does not shrink.
- `PRAGMA temp_store_directory`, `data_store_directory`,
  `soft_heap_limit` and `hard_heap_limit` fail with
  `not authorized`, reading as well as setting. They change
  SQLite settings that every database connection in the app
  shares.
- SQLite's defensive mode is on. Writes to `sqlite_schema` (even
  with `PRAGMA writable_schema = ON`) and to the internal tables
  of FTS and R*Tree indexes (`<name>_segdir`, `<name>_data` and
  the like) fail with `may not be modified`; write to the index
  table itself instead. `PRAGMA journal_mode = OFF` leaves the
  journal mode unchanged.

The host's own stores (frecency, website metadata cache,
clipboard history) open their databases through the same
storage layer and follow the same rules.

### `frecency`

Read-only. The host already records selections automatically
before dispatching `execute()` and applies score bonuses to
`search()` results — neither requires gadget code. The interface
exposes only:

```rust
frecency::is_enabled() -> bool
frecency::top_items(limit: u32) -> Vec<FrecencyItem>
```

Use `top_items` to drive empty-query "most-used first" ordering
in an empty-query browse mode (e.g. the emoji picker's). There is
**no `record` operation** in the WIT — gadgets cannot push
synthetic frecency events.

### `settings`

Gadget-namespaced reads only. The raw WIT (`settings::get(key) -> Option<String>`)
returns JSON-encoded values; the SDK's
`gadgets/gadget-sdk/src/settings.rs` wraps it:

```rust
let verbose: bool = settings::get_or("verbose", false);
let greeting: String = settings::get_or_else("greeting", || "(unset)".into());
```

Writes from the gadget side are deliberately not exposed — the
settings window is the single source of mutation. The
gadget reacts to changes through `LifecycleGuest::on_setting_changed`.

### `opener`

URL and path opening through the OS handler chain. Three
operations, each gated by a separate manifest field under
`[permissions.opener]`:

```toml
[permissions.opener]
schemes      = ["https", "http"]
open-path    = true
reveal-path  = true
```

```rust
opener::open_url("https://example.com")?;
opener::open_path("/Applications/Calendar.app")?;     // requires open-path=true
opener::reveal_path("/Users/me/Documents/report.pdf")?; // requires reveal-path=true
```

`open_path` and `reveal_path` take an absolute path. Any other string,
including a relative path and a URL, fails with `BackendFailure("relative
path")` and nothing is opened. Use `open_url` for URLs.

Errors come back as the `OpenerError` variant
(`PermissionDenied(String)`, `InvalidUrl(String)`,
`BackendFailure(String)`).

### `http`

Synchronous HTTP client. Declare allowed origins:

```toml
[permissions.http]
origins = ["https://api.duckduckgo.com"]    # or ["*"] for trust-all
```

```rust
use torchsnap_gadget_sdk::http::{HttpMethod, HttpRequest};

let response = http::fetch(&HttpRequest {
    url: "https://api.duckduckgo.com/?q=rust&format=json".into(),
    method: HttpMethod::Get,
    headers: vec![],
    body: None,
    timeout_ms: Some(5_000),
    max_body_size: None,
    insecure_tls: false,
})?;
```

Origins are normalized (`url::Origin::ascii_serialization`) at
manifest parse time, so spelling variants (`https://x/`,
`HTTPS://X`, `https://x:443`) all collapse to the same canonical
form. HTTP status codes (`4xx`, `5xx`) are **not errors** —
`HttpError` covers only transport-level failures
(`ConnectionRefused`, `Timeout`, `DnsFailed`, `TlsFailed`,
`InvalidUrl`, `Other`, `PermissionDenied`).

`insecure_tls: true` disables certificate validation — needed
for self-signed local daemons (Docker over TLS, k3s,
zerotier-one). The origin allowlist still gates which endpoint
the gadget can reach.

### `filesystem`

Read-only filesystem access through a manifest-declared
allowlist:

```toml
[permissions.filesystem]
read = [
    "${xdg-config}/myapp/config.toml",
    "/var/lib/myapp/data/*.json",
]
```

Glob syntax: `*` matches a single path segment, `**` matches
across segments. `?`, character classes, and brace alternation
are intentionally not supported.

Three operations:

```rust
filesystem::read_file(path) -> Result<Vec<u8>, FsError>
filesystem::file_exists(path) -> bool          // false on any failure
filesystem::metadata(path) -> Result<FileMetadata, FsError>
```

The host canonicalizes the requested path (resolving symlinks
to their real target) before matching against the canonicalized
manifest allowlist — a symlink that points outside the allow
set is rejected because the resolved real path no longer
matches.

### `assets`

Read files from inside the gadget's own `.torchsnap` archive (or
development directory). **No manifest opt-in** — every gadget
can read its own bundled files. Spatial isolation is enforced
by `validate_gadget_path`.

```rust
use torchsnap_gadget_sdk::assets::AssetsError;

match assets::read("data/seed.json") {
    Ok(bytes) => /* parse and use */,
    Err(AssetsError::NotFound) => /* optional asset, fall back */,
    Err(AssetsError::InvalidPath(msg)) => /* programmer bug */,
    Err(AssetsError::IoError(msg)) => /* archive corrupted */,
}
```

A file of an installed `.torchsnap` archive that decompresses to more
than 32 MiB is refused, and so is such a file of a gadget in directory
form: `read` returns `IoError` with ``gadget file
`<path>` exceeds the 33554432-byte decompressed size limit``. The WASM
component may reach 64 MiB and `manifest.toml` 1 MiB. An archive or
directory with a larger manifest does not open. A path in a gadget
directory that is not a regular file (a pipe, for instance) is refused
as well. Installing an archive whose component is larger, or whose
component entry is missing, fails with the reason. A larger component
that reaches the gadgets folder another way fails when the gadget
activates.

`assets::exists(path) -> Result<bool, AssetsError>` is cheap
(central-directory lookup for archives, `stat` for directories)
and useful for optional bundle-conditional fallbacks. Bytes
cross the WIT boundary in full on every `read`; gadgets that
need to keep an asset around should hold one copy in their own
linear memory after the first read.

### `command`

Run a system process. Gadgets declare repeated
`[[permissions.command]]` rules; each `run` call must match
exactly one rule. The SDK's
`gadgets/gadget-sdk/src/command.rs` provides a builder:

```rust
use std::time::Duration;
use torchsnap_gadget_sdk::command;

let result = command::run("git")
    .arg("log")
    .arg("--oneline")
    .arg("-n").arg("10")
    .timeout(Duration::from_secs(5))
    .invoke()?;
let stdout = String::from_utf8_lossy(&result.stdout);
```

The matcher is pure and the manifest validator rejects any pair
of rules whose argv shapes could both accept the same call, so
permission decisions never silently depend on rule ordering. No
shell, no PTY, no streaming; the host's store mutex serializes
calls. See ADR 0040 and ADR 0066 for the trust model.

Where the program runs depends on the rule's `cwd`:

- With a rule `cwd`, a call without `.cwd(...)` runs in that root
  (created if missing). A call with `.cwd(path)` must pass an
  absolute path without `..` that resolves to the root or a
  directory below it; anything else fails with
  `permission-denied`.
- Without a rule `cwd`, `.cwd(...)` fails with
  `permission-denied`, and the program runs in an empty directory
  the host creates for that one call and removes afterwards.

Nothing a gadget can write may act as configuration for the
program. The app data directory (every gadget's
`gadget-home/<id>/`, the installed packages, the host's stores)
and, for working directories and environment values, the gadget's
own package (`${gadget-archive}`) are off limits:

- The manifest is rejected when a rule `cwd`, a `path-under` root or
  a `literal`/`enum` value uses `${gadget-data}`, or, for `cwd` and
  env values, `${gadget-archive}`, and when a root or a path in a
  fixed value contains `..`.
- The install review refuses, and loading fails for, a rule whose
  resolved roots or fixed absolute paths lie in those areas.
- A call is denied when its working directory, or a path it passes
  for a `path-under` argument or env value, lies in or contains
  those areas. `~`, `~/Library` and `~/Library/Application Support`
  contain the app data directory, so they cannot be used.

The install review says for every command rule that the program runs
outside the gadget's sandbox with the user's rights, and marks a rule
"Any arguments" when an argv position (or the `rest` constraint) is
`any-string`, and "Any value" when a declared env value is.

The program gets a minimal environment, not Torchsnap's: `LANG`,
`LANGUAGE`, `LC_*`, `TZ` and `__CF_USER_TEXT_ENCODING` from the
host, `PATH` set to
`/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin`,
and `HOME` and `TMPDIR` pointing at empty directories of that one
call. A bare `binary` name is looked up on that `PATH`; a program
installed elsewhere needs an absolute `binary`. The lookup runs at
every call, so a bare name runs whichever program carries that name in
those directories at that moment. To pin one specific program, name it
by its absolute path.

`.env(key, value)` works only for keys the rule declares, each
with a value constraint from the argv vocabulary except `rest`:

```toml
[[permissions.command]]
binary = "git"
argv   = [{ kind = "literal", value = "log" }]

[permissions.command.env]
GIT_AUTHOR_NAME = { kind = "regex", pattern = "[A-Za-z ]{1,64}" }
```

An undeclared key, a value with a NUL byte or a value outside its
constraint fails with `permission-denied`. A `regex`, `glob` or
`any-string` value must not contain `/`; pass a path through a
`path-under` declaration, which hands the program the canonical
path. Fixed `literal` and `enum` values may name only absolute
paths. The manifest is rejected when a key is empty or contains
`=`, and for keys that make a program load or run other code:
`PATH`, `HOME`, `TMPDIR`, the `LD_*`, `DYLD_*`,
`GIT_CONFIG_KEY_*`, `GIT_CONFIG_VALUE_*` and `npm_config_*`
families, and the interpreter, pager, editor, ssh and git hooks
listed in `REJECTED_ENV_KEYS` in
`crates/torchsnap-core/src/wasm/manifest/permissions/command.rs`.

`opener`-class binaries (`open`, `xdg-open`, `start`, `cmd /c
start`) are rejected at manifest parse time — gadgets that want
"open with the registered application" use
`[permissions.opener] open-path = true` instead.

### `platform`

Runtime OS / arch detection. WASI does not expose either to
guests, and gadgets making platform-conditional decisions
(different binaries, different default paths, OS-gated
features) need the signal:

```rust
match platform::current_os() {
    platform::Os::Macos => /* … */,
    platform::Os::Linux => /* … */,
    platform::Os::Windows => /* … */,
    platform::Os::Other(name) => /* … */,
}
```

No permission required.

### `path_resolver` (WIT `path-resolver`)

Resolve `${...}` substitution variables at runtime. Useful when
constructing argv strings that must satisfy a `path-under`
constraint referencing host-resolved paths:

```rust
let helper = path_resolver::resolve("${gadget-archive}/bin/helper")?;
let result = command::run(&helper).arg("status").invoke()?;
```

Recognized variables: `gadget-data`, `gadget-archive`, `home`,
`xdg-config`, `xdg-data`.

### `website-metadata`

Shared host cache for per-domain title / description /
favicon. Gate with `[permissions]\nwebsite-metadata = true`.
The SDK's `gadgets/gadget-sdk/src/website_metadata.rs` flattens
the WIT's nested `Result<LookupResult, WebsiteMetadataError>`
into a `Metadata` enum and folds the (programmer-bug) error
variants into `Unreachable` after logging:

```rust
let icon = website_metadata::favicon_or(
    "example.com",
    EntryIcon::HeroIcon("globe-alt".into()),
);
```

`lookup_cached` never blocks; on cold miss it returns
`Pending` and schedules a background fetch (the next call
sees the populated cache). `lookup_blocking` waits for the
fetch (or coalesces with any in-flight request for the same
domain). Decoding the favicon waits at most ten seconds; a favicon
that could not be decoded in time is left out of the result and is
fetched again by a later lookup, at the earliest a minute later. In a
per-keystroke `search()` loop, prefer `lookup_cached`.

---

## Storage layout on disk

Per-gadget host-managed state lives under
`<app_data_dir>/gadget-home/<gadget-id>/`, separate from
gadget **code** which lives under
`<app_data_dir>/gadgets/`. SQLite databases use the
`.sqlite3` extension project-wide.

| Path                                                              | Owner           |
|-------------------------------------------------------------------|-----------------|
| `<app_data_dir>/gadgets/<id>.torchsnap`                           | User-installed gadget archives. |
| `<app_data_dir>/gadget-home/<id>/sql/storage.sqlite3`             | Per-gadget SQLite database. |
| `<resource_dir>/gadgets/`                                         | App-bundle gadgets (read-only). |

Uninstalling a user gadget removes both `gadgets/<id>.torchsnap`
and `gadget-home/<id>/` on the next start, before any gadget loads.
Until then the gadget keeps running and the uninstall can be undone.
See ADR 0035 (distribution), ADR 0051 (install review) and ADR 0018
(SQL storage).

---

## Discovery, bundling, and distribution

### Discovery roots (ADR 0035)

The host scans three roots at startup, in precedence order:

1. **System** — `<resource_dir>/gadgets/`. Shipped inside the
   app bundle; populated at build time from
   `gadgets/bundled.toml`.
2. **Dev** — the `gadgets/` directory of the checkout. Debug
   builds only; release builds never touch this root.
3. **User** — `<app_data_dir>/gadgets/`. Where user-installed
   `.torchsnap` archives land.

A gadget id can only be registered once; the first root to
claim a given id wins. Inside a single root, an archive
(`foo.torchsnap`) wins over a sibling directory (`foo/`).

The host tags each loaded gadget with a `GadgetSourceKind`
(`system`, `dev`, `user`, `builtin`); only `user` gadgets can
be uninstalled.

### Shipping with the app

The release bundle includes only gadgets listed in
`gadgets/bundled.toml`. To add one:

1. Add the gadget id (a directory name under `gadgets/`) to the
   list.
2. Run `just bundle`.

The `stage-bundled-gadgets` recipe rebuilds each listed gadget,
packages it as `.torchsnap` and copies it into
`target/bundled-gadgets/`. `tools/bundle-app` copies those archives to
`Contents/Resources/gadgets/` of `Torchsnap.app`
(`packaging/macos/resources.manifest`).

### Sharing a gadget with users

Send users the `.torchsnap` file. They open it in Torchsnap:
double-click in Finder, the Gadgets settings panel (file picker
or drag-drop), or its path on the command line. Torchsnap stages
a copy (archives over 16 MiB are rejected), shows a review with
the gadget's details and every declared permission, and installs
it to `<app_data_dir>/gadgets/<id>.torchsnap` when the user
confirms. The gadget loads after a restart (ADR 0051).

To ship an update, keep the `id`, raise the `version` (compared
as semver to label an update or an older version) and only append
SQL migrations. An archive with fewer migrations than the
installed version is refused. The review marks permissions the
installed version did not have as new.

In a debug build every gadget under `gadgets/` loads as a Dev
gadget, and installing an archive with a Dev gadget's id is
refused. Try the install flow in a release build.

### Trust model (ADR 0036)

There is no archive signing today. The sandbox is the WIT
capability surface: no ambient network access, read-only
filesystem through a manifest allowlist, write-only clipboard,
no thread spawning, no arbitrary process exec (only
manifest-declared rules). Users trust the source they got the
archive from; the host limits what the gadget can reach beyond
that. ADR 0036 documents the rationale and the triggers for
revisiting.

---

## Worked example: the `calculator` gadget

`gadgets/calculator/` exercises the full gadget authoring
surface in one place: prefix routing, SQL persistence, scheduled
retention, a settings page and reactive settings.

### Manifest

```toml
# gadgets/calculator/manifest.toml
[gadget]
id          = "calculator"
name        = "Calculator"
description = "Evaluate math expressions with history tracking"
version     = "0.1.0"
wasm        = "calculator_gadget.wasm"
icon        = "heroicons:calculator"
prefixes    = ["="]                            # exclusive routing on `=`

[settings]
heuristicEnabled = true
historyEnabled   = true
retentionDays    = 30

[storage.sql]
migrations = ["migrations/001_init.sql"]

[[tasks]]
id       = "retention-cleanup"
schedule = "*/30 * * * *"                      # every 30 minutes

[[settings-page.section]]
[[settings-page.section.item]]
type = "toggle"
key = "heuristicEnabled"
label = "Detect math expressions without prefix"

[[settings-page.section]]
[[settings-page.section.item]]
type = "toggle"
key = "historyEnabled"
label = "Save calculation history"

[[settings-page.section]]
title = "Retention"
[[settings-page.section.item]]
type = "slider"
key = "retentionDays"
label = "Keep entries for"
min = 1
max = 365
step = 1
format = { unit = "day", plural = "days", labels = { "365" = "1 year" } }
enabled-when = { key = "historyEnabled", is = true }

[[settings-page.section]]
title = "Statistics"
[[settings-page.section.item]]
type = "stats"
message = "settings_stats"
refresh = true

[[settings-page.section]]
[[settings-page.section.item]]
type = "action"
label = "Clear history"
description = "Permanently delete all calculation history"
message = "settings_clear_history"
style = "destructive"
confirm = "Delete all calculation history?"
```

### Gadget code (highlights)

State lives in `thread_local!` `Cell`s — `wasm32-wasip2` is
single-threaded, so plain interior mutability is sufficient.
`enable()` seeds them from settings; `on_setting_changed`
refreshes them when the user toggles the setting:

```rust
// gadgets/calculator/src/lib.rs (excerpt)

thread_local! {
    static HEURISTIC_ENABLED: Cell<bool> = const { Cell::new(true) };
    static HISTORY_ENABLED:   Cell<bool> = const { Cell::new(true) };
    static RETENTION_DAYS:    Cell<u32>  = const { Cell::new(30) };
}

impl LifecycleGuest for CalculatorPlugin {
    fn enable() -> Result<(), String> {
        HEURISTIC_ENABLED.with(|c| c.set(settings::get_or("heuristicEnabled", true)));
        HISTORY_ENABLED.with(|c|  c.set(settings::get_or("historyEnabled", true)));
        RETENTION_DAYS.with(|c|   c.set(settings::get_or("retentionDays", 30u32)));
        Ok(())
    }
    fn disable() {}
    fn on_setting_changed(key: String, _value: String) {
        // Re-read from the host store — the value arg is informational.
        match key.as_str() {
            "heuristicEnabled" => HEURISTIC_ENABLED.with(|c| c.set(settings::get_or("heuristicEnabled", true))),
            "historyEnabled"   => HISTORY_ENABLED.with(|c|   c.set(settings::get_or("historyEnabled", true))),
            "retentionDays"    => RETENTION_DAYS.with(|c|    c.set(settings::get_or("retentionDays", 30u32))),
            _ => {}
        }
    }
}
```

`search()` dispatches by `matched_prefix`:

- `Some("=")` → answer with the history rows that match the query.
- `None` and the query looks like math (heuristic regex match) →
  answer with an `InlineUi` response whose `results` are empty.
- Otherwise → contribute nothing.

The responses still carry a `view` name and a JSON `data` payload with
the evaluated expression. The launcher draws no view and shows only
`results`, so the calculator's computed result is not visible
(ADR 0078).

```rust
fn prefix_mode_search(query: &str) -> SearchResponse<Command> {
    let data = if query.trim().is_empty() {
        Some(json!({ "expression": query }).to_string())
    } else {
        let payload = match evaluate(query) {
            Ok(r) => json!({ "expression": query, "result": r.value, "resultType": r.result_type }),
            Err(error) => json!({ "expression": query, "error": error }),
        };
        Some(payload.to_string())
    };
    let history = if HISTORY_ENABLED.with(Cell::get) {
        query_history(&sql_storage::connection(), query)
    } else {
        vec![]
    };
    SearchResponse::CustomUi(ViewResponse { view: "history".into(), data, results: history })
}
```

`evaluate()` returns `Result<EvalResult, String>`, not a value
`json!` can serialize directly, so the search matches on it and
builds the payload from the `Ok` and `Err` arms separately.

The history rows in `results` are `ScoredEntry<Command>` values.
Each one carries `Command::Copy { expression, result }` in its
`primary` slot, labeled "Copy to Clipboard", and in its `copy` slot.
`execute()` answers that command by copying the result to the
clipboard and, with history enabled, recording it in the history
again.

The retention task piggy-backs on the SQL store and the
manifest-declared cron schedule:

```rust
impl TasksGuest for CalculatorPlugin {
    fn run_task(task_id: String) -> Result<(), String> {
        match task_id.as_str() {
            "retention-cleanup" => {
                let days = RETENTION_DAYS.with(|c| c.get());
                let db = sql_storage::connection();
                db.execute(
                    "DELETE FROM history WHERE created_at < datetime('now', ?)",
                    &[SqlValue::from(format!("-{days} days"))],
                ).map_err(|e| format!("delete: {e}"))?;
                Ok(())
            }
            other => Err(format!("unknown task: {other}")),
        }
    }
}
```

The settings page of the calculator sends `settings_stats` and
`settings_clear_history`. The Rust `Messaging` impl decodes these calls
and `copy` into its `Request` enum (`Copy`, `SettingsStats`,
`SettingsClearHistory`).

The full source is at `gadgets/calculator/src/lib.rs`; reading
it end-to-end is the fastest way to see every piece in
context.
