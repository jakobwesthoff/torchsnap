# Gadget Development Guide

This guide is the canonical reference for authoring Torchsnap gadgets. The
gadget system is built on the WebAssembly Component Model: gadgets are
sandboxed WASM components, written in Rust against a fixed WIT interface,
shipped as `.torchsnap` zip archives, and loaded at runtime by the host.

The gadget contract is the WIT in `gadgets/gadget-sdk/wit/`. It is two
packages: `torchsnap:host` (`deps/host/host.wit`) holds the services a
gadget calls, and `torchsnap:gadget` (`torchsnap-gadget.wit`) holds what a
gadget exports and the types the exports share (ADR 0026). The Rust SDK
(`gadgets/gadget-sdk/`) generates bindings from both and puts its own
types in front of them. When this guide and the WIT disagree, the WIT
wins.

The gadget API is at version 0.16: both packages, the SDK crate
`torchsnap-gadget-sdk` and the model crate `torchsnap-gadget-ui` are
`0.16.0` (ADR 0026), and a manifest declares `api = "0.16"`. The cut from
0.15 added the manifest key `platforms` (see [`[gadget]`](#gadget-required)),
which names the systems a gadget runs on. A gadget built for 0.15 does
not load: set `api = "0.16"` and build it again against the 0.16 SDK with
`cargo torchsnap build`. The cut from 0.14 to 0.15 added `local-now` to
`platform` (`time::local_now` in the SDK), the host's time with its UTC
offset, so a gadget can tell the local date. The cut from
0.13 to 0.14 gave the `full`, `too-large` and `busy` cases of `sql-error`
a text, like the other cases, so the error of a statement whose failure
made SQLite roll back the transaction can say so (ADR 0062): code that
matched `SqlError::Full`, `TooLarge` or `Busy` matches `Full(_)`,
`TooLarge(_)` or `Busy(_)`. The cut from 0.12 to 0.13 added `pick_file`, which asks the user for a
file, the manifest table `[query]` with `root = false`, batch statements
and transactions in `sql-storage` and file readers in `filesystem`. Until the
packages reach 1.0.0, every change to a package's WIT takes its next
minor, and a gadget built against the previous minor no longer loads:
rebuild it against the current SDK with `cargo torchsnap build` (ADR 0026).
The contract check that guards every change of the
API is described in
[the architecture overview](../Gadget-Architecture/01-overview.md#api-compatibility).

## Contents

- [Gadget model](#gadget-model)
- [Building a gadget from scratch](#building-a-gadget-from-scratch)
- [The `Gadget` trait](#the-gadget-trait)
- [Lifecycle](#lifecycle)
- [Query](#query)
- [Actions and messages](#actions-and-messages)
- [Views](#views)
- [Effects](#effects)
- [Work that takes time](#work-that-takes-time)
- [Timers](#timers)
- [Settings page](#settings-page)
- [Periodic work](#periodic-work)
- [Testing a gadget](#testing-a-gadget)
- [Limits](#limits)
- [Manifest (`manifest.toml`)](#manifest-manifesttoml)
- [Host APIs (WIT imports)](#host-apis-wit-imports)
- [Storage layout on disk](#storage-layout-on-disk)
- [Discovery, bundling, and distribution](#discovery-bundling-and-distribution)
- [Worked example: the Calculator gadget](#worked-example-the-calculator-gadget)

---

## Gadget model

A Torchsnap gadget is a WASM **component** built for the
`wasm32-wasip2` target. It imports the services of `torchsnap:host`
(logging, SQL storage, settings, requests and the rest) and exports the
interfaces of `torchsnap:gadget`: `lifecycle`, `gadget-events`, `query`
and `ui`. Only `lifecycle` (`enable`, `disable`) is required. The host loads every other export when the component has
it (ADR 0026). A gadget written with the Rust SDK implements one trait,
[`Gadget`](#the-gadget-trait), and `define_gadget!` answers every export
of the world from it.

The component is shipped inside a **`.torchsnap` zip archive**
containing:

- `manifest.toml`: gadget metadata, settings defaults, declared
  permissions, the settings page.
- `<id>_gadget.wasm` (or whatever path `manifest.toml`'s
  `gadget.wasm` field points at): the compiled component.
- Optional asset files (SQL migration scripts, JSON seed data,
  bundled icon images).

At launcher startup the host scans three roots
(`<resource_dir>/gadgets/`, the `gadgets/` directory of the checkout
in debug builds, and `<app_data_dir>/gadgets/`), parses each
manifest, **compiles** every gadget's component, and stages it.
Components are **instantiated lazily on enable**, so disabled gadgets
do not pay the per-instance memory cost (ADR 0017). Each enable
produces a fresh wasmtime `Store`; disable drops it.

There is **no `cargo-component`**. Gadget crates depend on the
`torchsnap-gadget-sdk` crate, which owns the
`wit_bindgen::generate!` invocation. A gadget compiles with
`cargo build --release` in the `gadgets/` workspace, whose default
target `gadgets/.cargo/config.toml` sets to `wasm32-wasip2`;
`cargo torchsnap build` (run by `just build-gadget`) runs that build and
puts the component where the app finds it, and `cargo torchsnap bundle`
(run by `just bundle-gadget`) also packs the archive (see
[Building](#building)).

---

## Building a gadget from scratch

The fastest path is to copy `gadgets/com-example-template/`. It is a working
starter with one `Gadget` impl: a catalog entry, results behind the
`tpl:` prefix, actions, a task that waits for the user to stop typing,
settings, a settings page with a statistics block, SQL storage, a
timer, and tests that run on the host target.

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
relative path. The SDK's `testing` feature, turned on for tests only,
lets the gadget's tests run on the host target (see
[Testing a gadget](#testing-a-gadget)). The release profile is shared at
the workspace level (`gadgets/Cargo.toml`, `[profile.release]`):

```toml
[package]
name = "mygadget-gadget"
version = "0.1.0"
edition = "2024"

[dependencies]
torchsnap-gadget-sdk = { path = "../gadget-sdk" }
serde = { version = "1", features = ["derive"] }
serde_json = "1"

[dev-dependencies]
torchsnap-gadget-sdk = { path = "../gadget-sdk", features = ["testing"] }

[lib]
crate-type = ["cdylib"]
```

Add any third-party crates you need (`regex`,
`blake3`, `ulid`, etc.). They are compiled into the WASM
component like any other dependency. The only constraint is that
they must build for `wasm32-wasip2` (no `mio`, no `tokio`, no
threads).

A gadget outside this repository depends on the SDK by git, at the tag
of the Torchsnap release it is built for, and keeps the release profile
and the default target in its own `.cargo/config.toml`.
`gadgets/com-example-template/` has that `.cargo/config.toml`, and its `Cargo.toml`
names the git source for a copy outside the repository. Its README lists
the steps.

### `src/lib.rs` skeleton

A gadget is one type that holds its state and implements `Gadget`.
`define_gadget!` registers it as the component:

```rust
use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;

struct MyGadget;

/// What the actions on this gadget's rows carry.
#[derive(Serialize, Deserialize)]
enum Msg {
    OpenDocs,
}

impl Gadget for MyGadget {
    type Msg = Msg;
    const PREFIXES: &'static [&'static str] = &["my:"];

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        info!("gadget enabled");
        Ok((MyGadget, Cmd::none()))
    }

    fn query(&self, request: &QueryRequest) -> (QueryResponse<Msg>, Cmd<Msg>) {
        if request.matched_prefix.is_none() || request.query.is_empty() {
            return (QueryResponse::nothing(), Cmd::none());
        }
        let row = ui::item("docs", "Open the docs")
            .subtitle(request.query.as_str())
            .primary("Open", Msg::OpenDocs)
            .scored(500);
        (QueryResponse::results(vec![row]), Cmd::none())
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::Msg(Msg::OpenDocs) => match opener::open_url("https://example.com/docs") {
                Ok(()) => Cmd::dismiss(),
                Err(e) => Cmd::show_message(format!("open URL: {e}")),
            },
            _ => Cmd::none(),
        }
    }
}

define_gadget!(MyGadget);
```

The prefix lives only in `PREFIXES`; the manifest names none (see
[Prefix routing](#prefix-routing-adr-0008-adr-0044)). The manifest of
this gadget grants the opener the `https` scheme
(`[permissions.opener] schemes = ["https"]`, see
[`[permissions]`](#permissions)).

`define_gadget!(MyGadget)` (`gadgets/gadget-sdk/src/lib.rs`) implements
every guest trait of the world on a private type that forwards each call
to the gadget, so a gadget writes nothing for an export it does not use.
`use torchsnap_gadget_sdk::prelude::*;` brings the trait, its types, the
service modules and the logging macros into scope.

### Building

`cargo torchsnap bundle [<dir>]` builds the gadget in `<dir>` (default:
the current directory), stamps its manifest and packs it.
`cargo torchsnap build [<dir>]` does the same without packing: it leaves
the component and the stamped manifest in the directory. Both are cargo
subcommands from the `cargo-torchsnap` crate of the Torchsnap
repository:

```sh
cargo install --git https://github.com/jakobwesthoff/torchsnap --tag v0.17.0 torchsnap-gadget-tool
```

In the repository, `just build-gadget mygadget` runs
`cargo torchsnap build gadgets/mygadget` and `just bundle-gadget mygadget`
runs `cargo torchsnap bundle gadgets/mygadget`, without installing
anything. `just build-gadgets` and `just bundle-gadgets` do the same for
every gadget. `cargo torchsnap bundle` works in this order, and writes
nothing before the manifest check passes. `cargo torchsnap build` stops
after step 4:

1. It reads the gadget API from the `torchsnap-gadget-sdk` the gadget
   resolves (`cargo metadata`): `major.minor` of the package line in the
   SDK's `wit/torchsnap-gadget.wit`. A gadget outside the repository gets
   the number of the SDK it builds with.
2. It sets `api` in `[gadget]` to that number (see
   [`[gadget]`](#gadget-required)). Comments and key order stay, and a
   second run changes nothing.
3. It checks the stamped manifest with the rules Torchsnap applies when
   it enables a gadget or reviews an install. Whatever Torchsnap would
   refuse stops the command with the same words: a bad `version`, a path
   that leaves the gadget, a permission key that does not exist, a
   `prefixes` key, a `[schedules]` or `[[tasks]]` table, and an `api` this Torchsnap does
   not run. A key Torchsnap ignores, or a database size
   past its cap, prints a `warning:` line and does not stop the build.
4. It runs `cargo build --release --target wasm32-wasip2` for the
   gadget's crate (the target must be installed:
   `rustup target add wasm32-wasip2`) and copies the component cargo
   reports to the path `gadget.wasm` names. The crate needs
   `crate-type = ["cdylib"]` in its `[lib]`.
5. It writes `<dir>.torchsnap` next to the directory, for example
   `gadgets/mygadget.torchsnap`. The archive holds every file under
   `<dir>` except `target/`, `Cargo.toml`, `Cargo.lock`, `.cargo/`,
   `src/`, `.gitignore` and `.git/` at the top of the directory, and any
   `*.torchsnap` file. A new file kind a manifest points at (migrations,
   assets) needs no change to the command.

`cargo torchsnap bundle --no-build [<dir>]` runs steps 3 and 5 for a
gadget that is built already. It does not run cargo and does not change
the manifest; it stops when the component is missing at the path the
manifest names and when the manifest's `api` is one Torchsnap does not
run.

A plain `cargo build --release -p mygadget-gadget` compiles the
component but copies nothing to the path the manifest names, so the app
does not see it.

### From the template to a running gadget

1. Copy `gadgets/com-example-template/` to `gadgets/<your-id>/`.
2. In `manifest.toml`, set `[gadget] id`, `name`, `description` and
   `wasm` (the file the build copies the component to, such as
   `mygadget_gadget.wasm`). In `Cargo.toml`, set `package.name` (such
   as `mygadget-gadget`).
3. Change `PREFIXES` in `src/lib.rs`. The template claims `tpl:`, and
   once it is built (`just build-gadgets` and `just test` build every
   gadget) it loads in a debug build too.
4. Add `<your-id>` to the `members` list of `gadgets/Cargo.toml`.
5. Run `just build-gadget <your-id>`.
6. Start the debug app with `just start`, or quit and start it again
   when it runs. The app reads the gadgets when it starts and loads a
   new build only at the next start. A gadget it has not seen before is
   switched on.

In a debug build the `gadgets/` directory of the checkout is a gadget
root of its own (see [Discovery](#discovery-bundling-and-distribution)).
There the directory `gadgets/<your-id>/` wins over
`gadgets/<your-id>.torchsnap`, so the app loads what the last
`just build-gadget` wrote, even when an older archive of the gadget
lies beside it.

---

## The `Gadget` trait

`Gadget` (`gadgets/gadget-sdk/src/gadget.rs`) is implemented on the type
that holds the gadget's state. `start` builds the value, the SDK keeps
it while the host has the gadget enabled and passes it to every call,
and `stop` takes it back. No `thread_local!` is needed.

| Item | Required | What it is |
|---|---|---|
| `type Msg` | yes | What actions on the gadget's rows carry, and what tasks and timers deliver. `Serialize + DeserializeOwned`. |
| `const PREFIXES` | no | The search prefixes the gadget answers behind. Default: none. |
| `start(ctx) -> Result<(Self, Cmd<Msg>), String>` | yes | The host enabled the gadget. |
| `stop(self)` | no | The host disables the gadget. |
| `update(&mut self, GadgetEvent<Msg>) -> Cmd<Msg>` | no | Everything gadget-wide that is not a query. |
| `subscriptions(&self) -> Vec<Sub<Msg>>` | no | The timers the gadget wants, asked for after every call. |
| `query(&self, &QueryRequest) -> (QueryResponse<Msg>, Cmd<Msg>)` | no | Every keystroke without a prefix, and behind one of `PREFIXES`. |
| `stats(&self, &StatsRequest) -> Result<StatsReply, String>` | no | Rows for a `stats` item of the settings page. |
| `catalog(&self) -> Vec<ui::Item<Msg>>` | no | The gadget's always-on entries, which the SDK publishes to the host (see [Catalog entries](#catalog-entries)). |
| `catalog_published(&mut self, &CatalogOutcome)` | no | What the host did with the list the SDK just published, when it refused the list. |

`QueryRequest` holds `query` and `matched_prefix`, `StatsRequest` holds
`item`, and `CatalogOutcome` holds `accepted` and `reason`. All
three are `#[non_exhaustive]`.

`GadgetEvent<Msg>` is what reaches `update`:

| Variant | When |
|---|---|
| `Msg(msg)` | The user ran an action on one of the gadget's rows, a task finished with its message, or a timer fired. |
| `SettingsAction(id)` | An `action` item of the settings page ran; `id` is the item's `id`. |
| `SettingChanged { key, value }` | One of the gadget's settings changed. `key` is relative to the gadget's namespace, `value` the JSON the host holds. |
| `Shortcut(id)` | A global shortcut of the manifest's `[shortcuts]` was pressed. |

`GadgetEvent` is `#[non_exhaustive]`, so a `match` on it ends in a `_`
arm. `StartContext` has no fields.

`query` takes `&self`. A gadget that changes state while it answers
keeps that state behind a `RefCell`: the zerotier gadget does for its
runtime (the authentication state and the network list), and open-url for
the domain its lookup task runs for.

`start`, `update` and `query` return a `Cmd`: the [effects](#effects) the
gadget asks the host for and the [tasks](#work-that-takes-time) it
starts. A `Cmd` is a value, so a test asserts on it.

`Gadget` is the only way to write a gadget with the SDK: actions,
settings actions, setting changes, shortcuts, timers and finished
requests all reach `update` through the `gadget-events` export.

---

## Lifecycle

ADR 0017 specifies the bridge model: the host **compiles**
every gadget's component once at launcher startup and caches the
resulting `wasmtime::Component`. **Instantiation** (linker setup,
`Store` creation, guest-side initial-state allocation) happens
lazily, on the first enable, and is repeated on every subsequent
re-enable after a disable.

### `start`

Called every time the gadget goes from disabled to enabled, through the
`lifecycle.enable` export. The host has already created the per-gadget
SQLite database file and applied any declared migrations *before* this
runs, so `sql_storage::connection()` is immediately usable. Typical
work:

- Read settings via `settings::get_or` / `get_or_else` into fields of
  the value.
- Seed in-memory caches from SQL or bundled assets.
- Start a task for work that waits, such as a download (bangs starts its
  network refresh from `start`).

Returning `Err(string)` signals that initialization failed: the
gadget stays off and its shortcuts are not registered. Settings show the
gadget as failed to start, with the error string as you wrote it, under
its switch. The switch stays on; the Retry button there starts the
gadget again (ADR 0012).

The tasks of the returned `Cmd` start at once. Of its effects only
`rerun_query`, `report_problem` and `clear_problem` reach the host;
no launcher is open when a gadget starts, so the others are dropped with
a warn record.

After `start` the host asks `query.describe` for the gadget's prefixes
(`PREFIXES`) and `ui.describe` for its views, and calls `update` once
with no events. That first call
carries what `start` and the tasks that finished meanwhile asked for.
Events that arrive before it wait (ADR 0044).

A switch that goes off while the gadget starts, and quitting the app
while a start runs, cut the start at once. The start then ends with the
error "the gadget was turned off while it started".

### `stop`

Called when the user turns the gadget off, and once at quit, through
the `lifecycle.disable` export. The bridge drops the `Store` after it
returns, so any state held in linear memory is reclaimed; `stop` only
needs to flush anything not already persisted. Most gadgets write a
log line or do nothing.

Turning a gadget off drops the calls that wait for it, stops its timers
and cancels its open requests. A call that is running gets up to 10
seconds to end, then the host cuts it: a guest loop stops at the next
50 ms tick, and a WASI wait or a SQL statement ends. A call that has
already run for more than 2 seconds, a query included, is cut at once. A gadget whose call
had to be cut gets no `stop`. A call that ends after the turn-off has no
effect (ADR 0044).

### Setting changes

When a setting under `gadgets.<gadget-id>.*` changes, `update` gets
`GadgetEvent::SettingChanged { key, value }`. `value` is the JSON value the
host holds. Rapid same-key writes are coalesced by the host's
`CoalescingDispatcher` (ADR 0013) before this fires, so each event
already carries the latest value, and no debouncing is needed on the
gadget side. A gadget keeps the value in a field of its state:

```rust
GadgetEvent::SettingChanged { key, value } => {
    if key == "history_enabled" && let Ok(enabled) = serde_json::from_value(value) {
        self.history_enabled = enabled;
    }
    Cmd::none()
}
```

### Crashes

A panic in the gadget, and a call the host answers with a failure that
wasmtime treats as a trap, turn the gadget off (ADR 0012). So does a
call that runs past one of its [limits](#limits). The switch goes off
and stays off after a restart. Settings show "<gadget> crashed and was
turned off. Details in the log file." on the Gadgets page and on the
gadget's own page,
and the launcher shows "<gadget> crashed and was turned off" above the
results. There is no Retry: turning the switch on starts the gadget
with a fresh instance. The host does not call `stop` on a crashed
instance. An `Err` that a gadget returns on purpose is not a crash.

---

## Query

A gadget can answer what the user types in three ways, in any
combination:

| Mode | Implements | When to use |
|---|---|---|
| Catalog | `catalog()` | Static or semi-static lists; the host fuzzy-matches them. |
| Query (always) | `query()` | Dynamic results merged with all other gadgets. |
| Query (prefix) | `query()` + `PREFIXES` | Exclusive routing when the query starts with the prefix. |

### `query(request)`

Called on every keystroke without a matching prefix, and behind one of
the gadget's `PREFIXES`. `request.query` is the text, without the prefix,
and `request.matched_prefix` is the prefix or `None`. It answers from the
gadget's state at once. Work that waits (a request, a command, a timer)
runs in a [task](#work-that-takes-time) that `query` may start in its
`Cmd`; the host honours no effect from `query`.

The answer is a `QueryResponse<Msg>`: optional rows and an optional
[inline view](#inline-view).

- `QueryResponse::nothing()`: the gadget takes no part in this query.
  On a [rerun](#running-the-query-again) the rows it sent before stay.
- `QueryResponse::results(rows)`: the gadget's rows for this query.
  `results(vec![])` is different from `nothing()`: it says the gadget
  took part and has no rows, which removes its earlier rows from the
  launcher.
- `QueryResponse::inline(view)`: an inline view and no part in the
  list; `.with_inline(view)` adds one to an answer with rows.

A row is built with `ui::item(key, title)` and ranked with
`.scored(score)`:

```rust
let row = ui::item("template-echo", query)
    .subtitle("Typed after the tpl: prefix")
    .icon(Icon::HeroIcon("puzzle-piece".into()))
    .primary("Run demo", Command::Demo)
    .scored(1000);
```

`key` identifies the row within its list, `title` is what the user
reads. The texts of a row, the title, the subtitle and the keywords, are
lines: a `&str` or a `String` is cleaned and cut to 256 graphemes on its
way in (`ui::Line::sanitized`). The other builders are `subtitle`, `icon`, `keywords`,
`title_highlights` and `subtitle_highlights` (strictly ascending UTF-16
code unit offsets the launcher draws in bold), the action slots (see
[Slots](#slots)) and `with_actions`, which sets every slot at once. The
row's fields are private, so a row can grow without a change to gadget
code.

The gadget is responsible for scoring and for computing the
highlight offsets. Frecency bonuses are applied **by the
host** after `query()` returns; gadgets do not need to layer
them in themselves.

The host checks every answer against one set of limits (ADR 0035),
among them 2 000 nodes and 512 KiB of text per tree and at most 512 rows.
The SDK sends the first 512 rows and writes a warn record for the rest.
A tree that does not decode as the types declare (a wrong type, a missing
field, an unknown kind, a value outside a closed set, a text that is no
line), a rule about the shape of the tree and a rule about a row's data
refuse it as a whole: the console names the path (the row's, for a row)
and the reason, and the gadget's rows for that query show as if it had
answered `nothing()`. A row's data rules are a key of 1 to 128 bytes, no
control characters and no other row's, a title that shows something, an
action command of at most 4 096 bytes and a label that is a line, and
highlight offsets inside their text. The builders clean and cut the texts
they are given (`ui::item("k", title)` takes a `&str` or a `String` and
makes it a line), and the SDK leaves out highlight offsets outside their
text; a title that shows nothing, a repeated key and the like are the
gadget's to keep out of a row built from data. Refusals are `gadget.ui`
warn records.

### Inline view

An inline view is one framed answer above the results, such as the
calculator's value of `2+2`. It needs `[permissions] inline-view = true`;
without it the host drops the view with a `gadget.ui` warn record. The
install review lists the permission as "an answer above the results,
without you asking for the gadget".

```rust
let value = ui::Primitive::from(ui::primitives::TextProps {
    text: ui::Block::sanitized("4"),
    size: ui::tokens::TextSize::ThreeXl,
    weight: ui::tokens::Weight::Semibold,
    ..Default::default()
});
let caption = ui::Primitive::from(ui::primitives::TextProps {
    text: ui::Block::sanitized("2+2"),
    size: ui::tokens::TextSize::Sm,
    color: ui::tokens::Color::TextSecondary,
    ..Default::default()
});
let content = ui::column(ui::Column {
    gap: 2.0,
    ..ui::Column::new(vec![value, caption])
});
let view = ui::InlineTree::new("result", "4", content)
    .with_actions(
        Actions::new()
            .primary("Copy to Clipboard", Command::Copy("4".into()))
            .copy(Action::new(Command::Copy("4".into()))),
    )
    .scored(1_000);
(QueryResponse::inline(view), Cmd::none())
```

`ui::InlineTree::new(key, title, content)` takes a key, the title a
screen reader and the footer name the view by, and the content, a tree
of primitives (see [Building a view's tree](#building-a-views-tree)).
`with_actions` gives it the action slots of a row, and their messages
reach `update` as `GadgetEvent::Msg`. The content is display only: an
actionable, a tabgroup, an overlay, a list, a grid or a scrolling `div`
in it refuses the view, and so do a blank title and a score above 1 000.

`scored(score)` ranks the view from 0 to 1 000. One inline view shows:
the highest score wins, a tie goes to a bundled gadget, then to the
lower gadget id. An answer without an inline view takes the gadget's
view back for the query, on a rerun too, so a gadget that wants to keep
its view sends it again.

The launcher draws the view above the results in the kit's `card`, 56 to
140 points high (`ui::MIN_CARD_HEIGHT`, `ui::MAX_CARD_HEIGHT`), as the
first entry of the results' selection; the focus stays in the search
field. The card centres a short content at its least height and grows
with a taller one; content that does not fit 140 points keeps its start,
and the card cuts its end. On a new query the view holds the selection:
Down moves to the first row, Up from the first row back to the view, and
the slot keys run the view's actions while it is selected.

A query's inline view has no session, so only `ImageSource::Asset(..)`
pictures (files of the gadget's package) reach it. A picture given by
key shows the placeholder, and the SDK writes a warn record when a query
answer names one. The markdown links of an inline view show as text and
open nothing.

A view the host refuses costs the gadget none of its rows. The
launcher's footer names the gadget and the rule for four seconds or
until the next key, at most once every two seconds per gadget.

### Prefix routing (ADR 0008, ADR 0044)

`PREFIXES` lists the prefixes the gadget answers behind. When a query
starts with one, the host strips the prefix and routes the query
**exclusively** to that gadget: no catalog runs and no other gadget is
asked. `matched_prefix` is `Some(prefix)` then, and `None` otherwise.
The longest matching prefix wins.

The prefixes live in the gadget's code only. The SDK reports
`PREFIXES` through `query.describe` right after the start, and the host
routes by that list. A manifest with a
`[gadget] prefixes` key does not load: "`[gadget] prefixes` is gone from
the manifest: list the prefixes in the gadget's code
(`Gadget::PREFIXES`)". The prefixes of a gadget that ships with
Torchsnap also stand in the `[prefixes]` table of `gadgets/bundled.toml`,
with the prefixes of its views.
The app compiles the table in and reserves those prefixes before any
gadget runs, whether or not the bundled gadget is switched on (see
[Shipping with the app](#shipping-with-the-app)).

A gadget that answers only through its prefixes and views can leave the
search without a prefix. With

```toml
[query]
root = false
```

in the manifest the host does not call the gadget's `query` for the
keystrokes typed without a prefix, so a gadget with a database behind a
view is not woken up by every letter of every other search. The prefixes and
the gadget's views work as before. A manifest without `[query]`, or without
`root`, means `root = true`: the host asks the gadget on every keystroke.

A prefix follows these rules. The host checks them on the described
list when the gadget starts. A prefix that breaks one keeps the gadget
from starting, and Settings show the reason under its switch.

- 1 to 8 characters and at most 16 bytes, not blank, and unchanged by
  the cleaning the launcher applies to text (no control or invisible
  characters).
- It does not start and end with a letter or digit, so plain typing
  never reaches it: `=`, `!g`, `tpl:` and `gh ` pass, `gh` does not.
- No prefix twice in one gadget.
- A gadget that does not ship with Torchsnap may not claim a prefix that
  starts with one a bundled gadget claims (`:s` under `:`).

Two running gadgets that claim the same prefix: a bundled gadget owns
it, else the one that started first, and the other keeps its other
prefixes. The gadget's Settings page lists its prefixes, and for one it
lost, "<gadget> owns this prefix, so this gadget is not asked for it".

### Catalog entries

`catalog()` returns the gadget's whole list of always-on entries, each
a `ui::Item` like a row (ADR 0046). The host keeps the list and matches
it against every query without a prefix itself, with `ui::Matcher`
over `title` and `keywords`, without calling the gadget.
The matches join the rest of the result list.

```rust
fn catalog(&self) -> Vec<ui::Item<Command>> {
    vec![
        ui::item("template-demo", "Template Demo")
            .subtitle("Template WASM gadget demo")
            .icon(Icon::HeroIcon("puzzle-piece".into()))
            .keywords(["template", "demo"])
            .primary("Open", Command::Demo),
    ]
}
```

The SDK asks for the list after `start` and at the end of every call
that ran `update`, and publishes it through the `catalog.publish` import
when it differs from the list it published last. The list is a function
of the gadget's value as `update` leaves it: a list that reads state a
`query` changes, a setting read with `settings::get` or the clock is
not published again by itself. Keep such state in the value and change
it in `update`. A list that depends on the query belongs in `query`.

The host scores each entry itself, so a score and highlights on an
entry are ignored. The SDK sends the first 512 entries and writes a warn
record for the rest. The host refuses a list over 2 000 nodes or 512 KiB
of text and a list with an entry that breaks a rule of a row (see
[Query](#query)), and the entries the host had stay; a refusal is a
`gadget.catalog` warn record. A new list counts from the next keystroke:
`Cmd::rerun_query` asks `query` again and does not match the catalog
again. The list ends when the gadget stops.

The host answers each publish with an outcome: whether it took the
catalog and, for a refused catalog, why. When the host refused the list, the SDK passes
the outcome to `catalog_published`, and only when it differs from the
one it passed last. The default writes a warn record, and a gadget
overrides it to react. A refused catalog is sent again after the next
call that may have changed it.

### Icons

Rows, catalog entries, the `icon` primitive in a view or an inline view,
and a list entry's icon and icon accessory take an `Icon`, with five cases:

```rust
pub enum Icon {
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
An `AssetIcon` path with a `..` segment is dropped with a warning.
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
references `website-metadata` returns (`torchsnap-favicon://localhost/...`)
are valid as an `AssetIcon` only as returned: a URL with that scheme
that the host did not issue loses its icon.

`AppIcon` carries a platform-native application identifier (a
bundle identifier on macOS, e.g. `com.if.Amphetamine`) and the
launcher renders that application's actual icon. It requires the
`app-icons` permission (`[permissions] app-icons = true` in
`manifest.toml`). If the application cannot be found, the entry is
shown without an icon.

---

## Actions and messages

### Messages

Every action carries a **message**: a value of the gadget's own `Msg`
type that says what running the action does. A message holds whatever
`update` needs. The bangs gadget, for example, puts the resolved search
URL into `Command::OpenUrl(url)`.

```rust
#[derive(Serialize, Deserialize)]
enum Command {
    OpenUrl(String),
    CopyUrl(String),
}

impl Gadget for BangsPlugin {
    type Msg = Command;

    // query() builds each row's actions from these messages.

    fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
        match event {
            GadgetEvent::Msg(Command::OpenUrl(url)) => match opener::open_url(&url) {
                Ok(()) => Cmd::dismiss(),
                Err(e) => Cmd::show_message(format!("open URL: {e}")),
            },
            GadgetEvent::Msg(Command::CopyUrl(url)) => match clipboard::write_text(&url) {
                Ok(()) => Cmd::dismiss(),
                Err(e) => Cmd::show_message(format!("copy URL to clipboard: {e}")),
            },
            _ => Cmd::none(),
        }
    }
}
```

The WIT carries a message as an opaque `string`. The SDK encodes the
message to JSON when rows leave the gadget, and the host stores it with
the row without inspecting it. When the user runs an action, the host
hands that string back in an `action` event of `gadget-events.update`,
and the SDK decodes it before `update` gets `GadgetEvent::Msg`. `update`
receives only the message of the triggered action, not the row's key
and not the slot. Messages never reach the launcher.

The SDK handles two failures itself:

- A row whose message fails to encode in `query()` or `catalog()` is
  dropped as a whole, and the SDK logs a warning.
- A message that fails to decode fails the action with a
  `command decode` error without calling `update`.

### Slots

A row's actions sit in fixed slots, one optional action per slot. The
slot alone decides the key that runs the action. An empty slot has no
key and no footer hint. A slot's key runs the action once per press: the
repeats of a key held down run nothing.

| Slot            | Key                          | Label when `None`   |
|-----------------|------------------------------|---------------------|
| `primary`       | Enter, or a click on the row | the entry's title   |
| `secondary`     | Cmd+Enter                    | the entry's title   |
| `copy`          | Cmd+C                        | "Copy"              |
| `reveal`        | Cmd+Shift+R                  | "Reveal in Finder"  |
| `delete`        | Cmd+Backspace                | "Delete"            |
| `open_settings` | Cmd+,                        | "Open settings"     |

Cmd+, opens Torchsnap's settings in every window. In the launcher it
runs the `open_settings` slot while the selected row or view entry fills
it, and opens Torchsnap's settings otherwise.

Outside macOS, Ctrl takes the place of Cmd. The default labels are
the same English text on every platform. `primary` and `secondary`
have no default label because their meaning differs per gadget, so
always give them one.

Each action is an `Action<Msg> { label: Option<String>, command: Msg,
destructive: bool }`. `Action::new(msg)` leaves the label to the slot
default, `Action::labeled(label, msg)` sets it, and a bare message
converts into an action with the default label. The slot builders on
`ui::item` and on `Actions` (which `with_actions` of a row and of an
inline view takes, and which a list entry, a button or an actionable of
a view holds) take a label for `primary` and `secondary` and an action
for the other slots:

```rust
/// A network row: Enter joins or leaves (`label` says which), Cmd+C
/// copies the id, Cmd+Backspace forgets the network.
fn network_row(network_id: &str, name: &str, label: &str) -> ui::Item<Command> {
    ui::item(network_id, name)
        .primary(label, Command::Toggle(network_id.to_string()))
        .copy(Action::labeled("Copy network id", Command::CopyId(network_id.to_string())))
        .delete(Action::labeled("Forget", Command::Forget(network_id.to_string())))
}
```

A second builder call for the same slot replaces the first.
The fields of `Actions` are public, so a gadget reads them and sets them
on a value from `Actions::new()` or `Default::default()`. A struct
literal does not compile outside the model crate, as `Actions` and
`Action` are `#[non_exhaustive]`. `Actions::iter()` yields the
filled slots as `(Slot, &Action<C>)` in the order of the table above.

The same message may fill several slots. The calculator's history
rows put one `Command::Copy { .. }` into both `primary` and `copy`,
so Enter and Cmd+C both copy the result.

`.destructive()` marks an action that cannot be undone, such as a
delete. On a result row and on a view's stop, the launcher asks before
it runs the action while the user has "Confirm destructive actions" on
in Settings (off by default): a dialog over the launcher asks
`<label>: <title>?`, or `<title>?` when the title starts with the label
as a whole word, with Cancel and a button that runs the action. With
the setting off, the action runs at once. A query's inline view drops
the flag.

### What an action answers

The `Cmd` that `update` returns for `GadgetEvent::Msg` says what the
launcher does next:

- `Cmd::dismiss()` hides the launcher.
- `Cmd::none()` keeps it open.
- `Cmd::open_settings()` hides the launcher and opens the Settings
  window on this gadget's section, or on the Gadgets page when the
  gadget has no settings section of its own. ZeroTier's "token not
  configured" row uses it: its `primary` action, labeled "Open
  settings", carries `Command::OpenSettings`, and `update` answers that
  message with `Cmd::open_settings()`.
- `Cmd::show_message(text)` is the action's failure. The launcher stays
  open and shows `<entry title> failed: <text>` in its footer until the
  user's next key press, action, query or selection change (ADR 0006).
  Beside the message the host still applies `rerun_query`,
  `report_problem` and `clear_problem`. It drops the message when the
  answer also closes the launcher (`dismiss`, `open_settings`) or asks
  for a view, and of several messages it shows the first. The test
  drivers fail an action that returns a message beside any other
  effect, so return the message alone.
- `Cmd::open_view(..)` opens a view of the gadget in the result list's
  place (ADR 0005). Escape on an empty field brings the result list back
  with its query and the row the action ran on. A view the gadget holds
  a prefix for, such as the calculator's `=`, opens as if the prefix and
  the query were typed: the field shows both, and Escape treats them as
  typed text, by default clearing the field and closing the view, with no
  way back to the result list. A view the gadget does not list shows
  `<gadget>: this view is not available` in the footer.

An action that has work to wait for (a request, a command) answers at
once, usually with `Cmd::dismiss()`, and starts that work as a task in
the same `Cmd` (see [Work that takes time](#work-that-takes-time)). The
awake and zerotier gadgets do so: the launcher closes at Enter, and a
failure goes to the developer console and the log file.

On the host side, the launcher calls `LauncherPort::execute` with the
entry's source gadget, its id, the slot and the number of the key press.
The host records the selection for frecency, looks up the entry from the
current search by `(source, id)`, and sends the message in that slot to
the gadget as an `action` event that runs alone in its own `update` call
(ADR 0044). If the entry is not in the current search or the slot is
empty, the host logs it and keeps the launcher open without calling the
gadget. The launcher waits at most 3 seconds for the call to start and
then 12 seconds, the [slow time](#limits) of a long call (10 seconds) plus 2; a call
that does not start in time fails the action with "the gadget did not
answer in time", one that does not answer in time with "the gadget is
still working on it". The call goes on, and its answer is carried out as
a task's message would be: a `show_message` or `dismiss` still reaches
the launcher while it is shown and nothing was done in it since, and
`open_view` or `open_settings` are dropped.

---

## Views

A view is a screen of the gadget's own that the launcher shows in the
place of the result list (ADR 0005). Each open view is a session: the
gadget keeps one model per session, and the host calls it with that
session's events. A gadget has at most 8 sessions at once.

### The `View` trait

`View` (`gadgets/gadget-ui/src/view.rs`) is implemented on the type that
holds one session's model:

| Item | Required | What it is |
|---|---|---|
| `const NAME` | yes | The view's name. `ViewRequest` and the host's routing use it. |
| `const TITLE: Option<&str>` | no | What people call the view, such as "Calculator". The gadget's Settings card says "Opens the Calculator view" by it. Default: none, and the card shows `NAME`. |
| `const PREFIX: Option<&str>` | no | Typing this prefix opens the view. The host reads it once after the gadget is enabled, before any query, and checks it against the rules of [Prefix routing](#prefix-routing-adr-0008-adr-0044). Default: none. |
| `const RECORD_FRECENCY` | no | Whether the host records frecency for the view's items when one of their actions runs. Default: `false`. |
| `type Context` | yes | What the view shares with its gadget, which is the gadget type. `open`, `update` and `close` get it; `view` does not, as a tree is a function of the model alone. |
| `type Msg` | yes | The view's messages. They ride in the tree as action payloads and in `notify`, so they are `Serialize + DeserializeOwned`. |
| `open(context, OpenRequest) -> Result<(Self, Cmd<Msg>), String>` | yes | Builds the model. It runs again when the view stack goes back to the view, so keep it cheap: that rebuild carries no user event, and the host drops every effect of it but `show_message`. An `Err` opens nothing, and the host shows the text with the gadget's name. |
| `update(&mut self, context, Event<Msg>) -> Cmd<Msg>` | yes | Reacts to one event. |
| `view(&self) -> ui::Primitive<Msg>` | yes | The whole view as a tree of primitives, every row of its lists and grids included (see [Building a view's tree](#building-a-views-tree)). |
| `image(&self, key) -> Option<Arc<[u8]>>` | no | The bytes of the image the tree shows under `key` (see [Images](#images)). Default: none, and the image shows its placeholder. |
| `subscriptions(&self) -> Vec<Sub<Msg>>` | no | What the session listens to while the model is as it is. |
| `close(self, context)` | no | The session ended while the gadget still runs. After a crash it is not called. |

`OpenRequest` holds the launcher's text after the prefix (`query`) and
the free text of the request that opened the view (`argument`, such as
an item id). `Event<Msg>` has these variants:

| Variant | When |
|---|---|
| `Query(text)` | The launcher's text after the prefix changed. The host sends only the newest of several that wait. |
| `Selected { stop_key_path, key }` | The selection rested on an actionable or row: `key` is its key and `stop_key_path` the key path of the tabgroup, list or grid it is in, since a key is unique only among its siblings. Both are `None` when nothing is selected. Only while the view subscribes with `Sub::selection()`. It is also the first event after the open, and one the host sends when a new tree removed the selected key. |
| `SettingChanged { key, value }` | A setting the view subscribed to with `Sub::setting(key)` changed. |
| `Msg(msg)` | An action the user ran, a timer of `Sub::every(key, interval, msg)` or a `notify`. |

The gadget lists its views in `define_gadget!`. Each view's `Context` is
the gadget type:

```rust
define_gadget!(Notes, views: [NotesView, NoteView]);
```

One call runs `update` once per event, in order, then `view` and
`subscriptions` once, and sends the tree only when it changed. The host
opens only the views of that list. A request for another shows
`<gadget>: this view is not available` in the footer.

A gadget whose actions all belong to its views has no use for
`Gadget::Msg`. It names `Never`, a type with no values, as the emoji
picker does: `type Msg = Never;`.

### Opening a view

- By prefix: `const PREFIX`. A gadget's Settings card lists these under
  "View prefixes".
- By an effect: `Cmd::open_view(ViewRequest::new::<NoteView>().argument(id))`
  from the action of a row or a catalog entry, or from a shortcut. The
  tables under [Effects](#effects) say where `open-view` is honoured.
  `.query(text)` sets the query the launcher opens with.

`ViewRequest::new::<V>()` takes the view's type. Where Escape leads after
an open is described under [What an action answers](#what-an-action-answers)
and [Effects](#effects).

### What a view's calls may ask for

The host judges the `Cmd` of a view call by what the call was:

| Call | Effects the host honours |
|---|---|
| The user's open, and an update with a user event (typing, an action, a selection) | `dismiss`, `close-view`, `open-view`, `show-message`, `set-query` and `select`; `open-settings` only when the call answers what the user typed or ran |
| The rebuild when the view stack goes back to the view, and an open without a user event | `show-message` |
| An update without a user event (a timer, a `notify`, a setting change) | `show-message` and `close-view` |
| Any of them | `rerun-query`, `report-problem` and `clear-problem`, which a view asks for through `to_gadget` |

`extension` is dropped. A tree the host refused loses its `set-query`
and `select`, which point into a tree the launcher never shows. The
gadget's console names an effect the host dropped.

A view runs tasks. `Cmd::task(key, future)` and `Cmd::run(key, future)` in
`open` and `update` start tasks that belong to the view's session, and they
await `http::fetch`, `command::run(..).output()`,
`website_metadata::lookup` and `time::sleep` while the launcher goes
on answering. The message of a finished `Cmd::task` reaches `update` as
`Event::Msg`, before the next event of the same batch. A key is per
session, and a new task under a running key drops the old one and cancels
what it waited on. Closing the session cancels every request its tasks
started, also when the view's `close` never runs. A call runs at most 64
rounds of tasks; what is still ready runs in the next call, which the host
makes without events and without a stamp.

A request a task starts inherits the stamp of the call that started it,
which is the newest stamp among the call's events (a completion's
included) and the open's stamp for an `open`. The stamp lives 30 minutes
(`UserStamp::TTL`). A sleep never lends one, so a task that sleeps and
then asks for `dismiss` is dropped. A task's message is judged like an
update with a user event while it still carries a stamp, that is while the
request was started by a user event less than 30 minutes ago, except that
`open-settings` needs the user's own keystroke. Without a stamp it is judged
as an update without a user event. The tree a task's message produces takes the dwell like any tree
that answers nothing the user typed or ran. A task started through
`to_gadget` runs in the gadget scope, and its requests carry no stamp of
the view's.

A task of a view can wake a task of the gadget or of another session, with
a oneshot, say. The host then makes a call of that owner without events.
Eight such wakes in a row since the last call that carried an event run at
once, and every later one waits 50 ms; the console says so at the 200th.
Closing a view drops its tasks, which can wake a gadget task, so after a
view's `close` that the launcher's close made, and only when the gadget
exports `gadget-events`, the host calls the gadget once more. A close at
turn-off, quit or crash makes no such call.

### Talking to the gadget and to other sessions

- `Self::to_gadget(message)` in a view's `update` (`ViewExt`, or
  `torchsnap_gadget_sdk::to_gadget::<Gadget, _>(message)`) delivers
  `message` to the gadget's `update` as `GadgetEvent::Msg`, in the same
  call. In one view call the order is: the view's `update`, the gadget's
  `update` for each `to_gadget`, each reply asked for with `.then(reply)`
  to the view's `update`, and last the view's `view`, so the tree of the
  call shows what the gadget did. The gadget's `update` shares the view
  call's time limit, so long work belongs in a task it starts.
- `Self::to_gadget(Delete(key)).then(Reload)` hands the view `Reload`
  once the gadget's `update` ran for `Delete`. One event leads to at most
  16 replies.
- `notify::<V>(&message)` delivers `message` to every open session of the
  view `V` as `Event::Msg`, in each session's next call. It returns at
  once and does nothing without a session.

### Building a view's tree

`view` returns a tree of primitives, `ui::Primitive<Msg>`, the same tree
the host draws for its own screens ([the gadget UI
specification](../spec/gadget-ui.md) describes each primitive). A view
builds most of it with the shared components in `ui`, functions that
return a `ui::Primitive`: `list_entry`, `list`, `grid`,
`list_with_detail`, `column`, `scroll_area`, `group`,
`horizontal_divider`, `vertical_divider`, `spacer`, `facts`,
`status_line`, `badge`, `code`, `button`, `empty_state`, `dialog`,
`progress`, `spinner` and the placeholders. A component with more than
two inputs takes a struct of the same name: `new` takes what it needs,
such as `ui::List::new(key, label, rows)`, the other fields start at
their defaults, and a struct update (`..ui::List::new(..)`) sets them.
`list_entry`, `list`, `grid`, `list_with_detail`, `column`, `code`,
`facts`, `button`, `empty_state` and `dialog` work this way. A text input takes
anything that converts into a `ui::Line` or `ui::Block`, an optional one
an `Option<ui::Line>`, and a length is a number of points (`f32`). A
primitive the components do not wrap, such as a `text`, a `markdown` or
an `image`, is its props type from `ui::primitives` turned into a node
with `ui::Primitive::from(..)`. The tokens (sizes, colours, axes) are in
`ui::tokens`. The heights the components draw at are constants beside
them, such as `ui::SECTION_HEIGHT`, and `ui::EntrySize::height()` gives a
list entry's.

A view in the launcher is as tall as its content, at most the view area
of a full page of result rows (448 points), and the card follows its
height (ADR 0049). A list, a grid or a scroll area that holds more stops
at the area and scrolls the rest. A column that grows (`grow` 1) has no
free height to grow into, so a spacer, a centred empty state or facts at
a detail's bottom end under the content. A view that wants the whole
area, such as the clipboard history or the dictionary's hits, sets its
root's least height to 100 %:

```rust
let mut view = ui::list_with_detail(ui::ListWithDetail::new(list, detail));
if let ui::Primitive::Div(root) = &mut view {
    root.sizing.min.height = ui::Size::Fraction(1.0);
}
```

The host reads the least height on a root `div` only. A view whose root
is another primitive, such as an empty state with actions, wraps it in a
column that asks for the whole area.

A view also gets the whole area while a dialog is open over it. Before
its first tree, the view shows one placeholder row.

Text in the tree is a `ui::Line` (a label, a title) or a `ui::Block`
(the text of a `text`, the source of a `markdown`). A `&str` or a
`String` converts into a line with `.into()`, which cleans it and cuts
it to 256 graphemes; `ui::Block::sanitized(text)` does the same for a
block of up to 128 000 characters.

The host checks every tree before it shows it and refuses a tree that
breaks a rule, with the node's path and the reason in the gadget's
console; it repairs nothing, as it repairs no row of a search answer or a catalog either. Among the rules: a key is 1 to 128 bytes
and unique among its siblings, no two scrolling `div`s, tab groups,
lists or grids share a key path, a tree holds at most 2 000 nodes,
512 KiB of text in all its strings, one `overlay` and 256 images, and
at most one `div` marked `scrolled_by_search_field` in the view's base
layer and at most one inside the overlay.

### Lists

`ui::list(ui::List { .. })` is a virtual list: it draws only the rows
in view. `ui::List::new(key, label, rows)` is a list of `Single` rows
without sections. `key` names the list's excerpt and keeps its scroll
offset from tree to tree, `label` names it for a screen reader, and
`rows` is a `Vec` of rows or a `ui::RowSource` that builds them (see
[Long lists](#long-lists)). Every row is `size` high, `sections` puts
headers above rows, and `active` makes the list the stop that takes the
search field's keys (see [Keys and tab stops](#keys-and-tab-stops)). A
row is any tree, usually a `ui::list_entry`:

```rust
fn view(&self) -> ui::Primitive<Msg> {
    if self.notes.is_empty() {
        return ui::empty_state(ui::EmptyState {
            icon: Some(Icon::HeroIcon("document-text".into())),
            description: Some("Notes you write show up here".into()),
            actions: Some(("empty".into(), Actions::new().primary("New Note", Msg::New))),
            ..ui::EmptyState::new("No notes")
        });
    }
    // Pinned notes first, under a section of their own.
    let (pinned, rest): (Vec<&Note>, Vec<&Note>) =
        self.notes.iter().partition(|note| note.pinned);
    let mut sections = Vec::new();
    if !pinned.is_empty() && !rest.is_empty() {
        sections.push(ui::primitives::Section {
            title: "Pinned".into(),
            first: 0,
        });
        sections.push(ui::primitives::Section {
            title: "Notes".into(),
            first: pinned.len() as u32,
        });
    }
    let rows: Vec<_> = pinned.into_iter().chain(rest).map(row).collect();
    ui::list(ui::List {
        size: ui::EntrySize::Double,
        sections,
        ..ui::List::new("notes", "Notes", rows)
    })
}

fn row(note: &Note) -> ui::Primitive<Msg> {
    ui::list_entry(ui::ListEntry {
        icon: Some(Icon::HeroIcon("document-text".into())),
        subtitle: Some(ui::Subtitle::Text(note.excerpt.as_str().into())),
        size: ui::EntrySize::Double,
        accessories: vec![ui::Accessory::Time {
            unix_seconds: note.changed,
        }],
        actions: Actions::new()
            .primary("Open", Msg::Open(note.id.clone()))
            .delete(Action::labeled("Delete", Msg::Delete(note.id.clone())).destructive()),
        ..ui::ListEntry::new(note.id.as_str(), note.title.as_str())
    })
}
```

- `ui::ListEntry::new(key, title)` is an entry with a title only; the
  other fields fill in the rest. `key` names the entry among its
  siblings and keeps its selection from tree to tree.
- A row has one action. A row the user can select is an actionable at
  the row's root, as a `ui::list_entry` is, and its key is the row's
  key. Further actions of the row go into its slots (`secondary`,
  `copy`, `reveal`, `delete`, `open_settings`), which the slot keys and
  the footer run. An actionable anywhere else in a row, such as two
  buttons side by side in a `div`, refuses the tree. A row without an actionable
  shows no selection and runs nothing. A grid's cells follow the same
  rule.
- `ui::EntrySize` sets the entry's height and the lines of its subtitle:
  `Single` (56 points, one line, the default), `Double` (76 points, two),
  `Triple` (96 points, three) and `Compact` (44 points, one line). The
  list takes the same size, so its rows are as high as its entries.
- `ui::EntryText::Small` sets the title in `sm` and the subtitle in `xs`
  instead of `base` and `sm`.
- The subtitle is a text (`ui::Subtitle::Text`) or a relative time kept
  current (`ui::Subtitle::Time { unix_seconds }`).
- `accessories` stand at the entry's end: `ui::Accessory::Text`, `Time`,
  `Badge { label, scale }` and `Icon`.
- `title_highlights` and `subtitle_highlights` are UTF-16 offsets the
  entry draws highlighted. The entry sorts them and drops repeats; a
  `text`'s own `highlights` must be strictly ascending, or the host
  refuses the tree.
- A `ui::primitives::Section` gives a section's title and the index of
  its first row in the whole list. Sections start in order, each on a
  row of its own, and each takes a header `ui::SECTION_HEIGHT` (28)
  points high above its first row.
- While there is nothing to list, a view shows `ui::empty_state` in the
  list's place, as the clipboard history does.
  `ui::EmptyState::new(title)` has no icon, hint or actions. With
  `actions: Some((key, actions))`, the empty state is an actionable keyed
  `key`, and a click runs its primary action.
- `Cmd::select(key)` selects the actionable keyed `key` in the first stop
  in tree order that holds it. `Cmd::select_in(stop_key_path, key)`
  selects it in the tabgroup, list or grid at that key path, for a key
  more than one stop holds.

The list is a stop of Tab. While the search field has focus and the list
is the stop that takes the field's keys, Up, Down, PageUp, PageDown and
Return go to it (see [Keys and tab stops](#keys-and-tab-stops)). Moving
the pointer over a row selects it, and a click runs its primary action.

A view filters its list itself, from the query of `Event::Query`, with
`ui::Matcher`, the launcher's matcher, which the host's catalog
search uses too. Searching and showing are two steps:

- `matcher.rank(items, |item| matcher.score(&texts))` keeps the items
  the closure scores, best first, as `ui::Hit { index, score }`; items of
  equal score keep their order. The closure may add its own bonus, or
  return `None` for an item that never shows.
- `matcher.score(&texts)` matches each of an item's texts on its own and
  takes the best. The first text is the item's name: a later text scores
  one point below the same match on it, so of two items that match alike,
  the one whose name holds the query ranks first. When no text holds
  every word of the query, it matches
  the texts joined by spaces, so the words may fall into different texts.
  It reads the texts as given, borrowed, so a search over thousands of
  items builds nothing.
- `matcher.highlights(shown)` returns the UTF-16 offsets of the matched
  letters in `shown`, the exact string a row draws, such as a cleaned
  `ui::Line`. It is empty when `shown` alone does not hold every word.
  Call it for the rows that are built, in a `RowSource` too: the matcher
  is `Send + Sync`.

```rust
fn filtered_rows(notes: &[Note], query: &str) -> Vec<ui::Primitive<Msg>> {
    let matcher = ui::Matcher::new(query);
    matcher
        .rank(notes, |note| matcher.score(&[&note.title, &note.excerpt]))
        .into_iter()
        .map(|hit| {
            let note = &notes[hit.index];
            let title = ui::Line::sanitized(&note.title);
            let excerpt = ui::Line::sanitized(&note.excerpt);
            ui::list_entry(ui::ListEntry {
                title_highlights: matcher.highlights(title.as_str()),
                subtitle_highlights: matcher.highlights(excerpt.as_str()),
                subtitle: Some(ui::Subtitle::Text(excerpt)),
                ..ui::ListEntry::new(note.id.as_str(), title)
            })
        })
        .collect()
}
```

A query of only spaces, or of a lone `^` or `!`, is blank
(`matcher.is_blank()`): every text scores 0 and lights nothing, so the
items keep the gadget's order. A view that shows something else for a
blank query asks `is_blank` first. An empty result of a list that had
items means the query left nothing, so the view can say "No matches".

### Long lists

`view` returns every row of its lists and grids. The SDK cuts the
finished tree before it sends it (`torchsnap_gadget_ui::excerpt`), and
the author does not see the threshold:

- Every list or grid is cut to the excerpt the launcher asked for at its
  key path, at most 512 items and 1 000 nodes, and carries the count of
  all its items as `total` and the index of its first sent item as
  `offset`. A short collection is one excerpt from 0 with all its items.
  The launcher asks for other excerpts as the user scrolls.
- A `RowSource` builds only the rows the excerpt sends, plus the one that
  did not fit the node budget.
- An excerpt centres on the key of a `select` effect, in the collection
  the effect names or else in the first collection in tree order that
  holds it; else it starts at the top after
  a query change; else, as the view opens, it centres on the item the
  host remembered; else it starts where the launcher asked. A collection
  the launcher has not asked about sends the items from the top that the
  node budget holds, at most 512: all of a short one.
- Each excerpt takes up to 1 000 nodes. A tree that still holds more than
  2 000 nodes goes as it is and the host refuses it; the SDK writes a
  warn record with its node count, so show less beside the lists.
- A row must stay under the excerpt's budget of 1 000 nodes. An excerpt
  whose first wanted row alone is over it sends no row, and the SDK
  writes a warn record with the row's node count and the budget.
- The SDK also warns of a list or grid higher than 2^24 points, its rows
  and section headers together (a grid's cells at
  `2 × min_cell_width / aspect` each), which the host refuses.
- A row the gadget has not sent yet draws as the list's placeholder, a
  pulsing outline of an entry that shows after 150 ms. While the
  selection rests on such a row, its placeholder draws selected.
- A collection has at most 4 096 sections. The SDK leaves them as they
  are, and the host refuses a tree with more, naming the list's path.

A long list builds its rows from a source instead of a `Vec`, so a call
of `view` builds only the rows the SDK sends:

```rust
struct History {
    entries: Arc<[Entry]>,
}

fn view(&self) -> ui::Primitive<Msg> {
    let entries = Arc::clone(&self.entries);
    let rows = ui::RowSource::new(entries.len(), move |range| {
        entries[range].iter().map(history_row).collect()
    });
    ui::list(ui::List::new("history", "History", rows))
}
```

`RowSource::new(total, build)` holds `total` rows and calls `build` with
a range inside `0..total`, which answers one row per index, in order.
The closure owns what it reads, usually through an `Arc`, and is `Send`
and `Sync`. The SDK calls it as follows:

- The excerpt's rows are built a few at a time, from where it starts: one
  row first, as its nodes are known only once it is built, then as many
  as the rest of the 1 000-node budget holds at that row's size, and so
  on until a row does not fit or the excerpt has `count` rows. A call of
  `view` builds the rows sent and at most one more, the first that did
  not fit. Keep `build` cheap per row and able to answer a range of any
  length, down to one row.
- When the excerpt would run past the end, the SDK builds the last rows
  from the back, up to `count`, and keeps what the budget takes.
- To centre on the key of a `select` effect, or on the remembered item
  as the view opens, the SDK builds rows 256 at a time from the top
  until it finds the key, and keeps none of them.
- Nothing else builds rows. `rows.built()` reads the rows that are
  built: all of built rows, none of a source. `rows.build_all()` builds
  every row, for a test that looks at a view's rows. Two collections
  compare without building: a source equals only a copy of itself.

A view that filters filters to indices and builds rows for the range:
the calculator matches its whole history in `view` and its source builds
the rows of the matches asked for, the emoji picker keeps its matches in
an `Arc<[_]>` and builds the cells of the range. `ui::Grid` and the
list of a `ui::ListWithDetail` take a source too.

### Grids

`ui::grid(ui::Grid::new(key, label, min_cell_width, aspect, cells))` is
a virtual grid. The host takes as many columns as cells of
`min_cell_width` points fit, shares the width evenly between them and
makes each cell `aspect` times as wide as high.
`active` marks the grid as `ui::List`'s does. A cell is any tree; an
actionable makes it an entry to pick:

```rust
fn emoji_grid(matches: &[Emoji]) -> ui::Primitive<Msg> {
    let cells: Vec<_> = matches.iter().map(cell).collect();
    ui::grid(ui::Grid::new("emoji", "Emoji", 64.0, 1.0, cells))
}

fn cell(emoji: &Emoji) -> ui::Primitive<Msg> {
    let glyph = ui::Primitive::from(ui::primitives::IconProps {
        icon: Icon::Emoji(emoji.glyph.clone()),
        size: ui::tokens::IconSize::Lg,
        color: ui::tokens::Color::Text,
        color_in: Default::default(),
        label: None,
    });
    ui::Primitive::from(ui::primitives::ActionableProps {
        key: emoji.glyph.clone(),
        label: emoji.name.as_str().into(),
        actions: Actions::new().primary("Copy to Clipboard", Msg::Copy(emoji.glyph.clone())),
        disabled: false,
        query_preview: None,
        child: glyph,
    })
}
```

Up and Down move by a line of cells, Left and Right by a cell. While
the grid has one column, Left and Right stay with the search field and
move its cursor. The actionable's `label` is what a screen reader says
for the cell.

The host draws nothing under a grid. A view that names the selected cell
draws the line itself: it subscribes with `Sub::selection()`, keeps the
key `Event::Selected` brings, and puts the line under the grid in its
tree. The emoji picker (`gadgets/app-torchsnap-emoji-picker/`) shows the selected
emoji's shortcode and name there, with the query's matches as the texts'
`highlights`, and stands the grid in a `div` that grows into the room
the line leaves, with a least height of 0, so the grid scrolls inside
it.

### Ranking and frecency in a view

`ui::Matcher` scores on the catalog's scale, so a search's rows sort
among the catalog's results as the catalog's own do. A search ranks its
rows as a view ranks its list (see [Lists](#lists)) and answers with
`ui::item(key, title).title_highlights(matcher.highlights(shown_title))`
and `.scored(hit.score)` for the hits it keeps. A blank query scores every
row 0. `ui::highlight::chars(text, char_indices)` and
`ui::highlight::range(text, byte_range)` turn char indices or a byte
range into the strictly ascending UTF-16 offsets highlights take, for a
gadget that matches itself.

A view with `RECORD_FRECENCY` has its items recorded when one of their
actions runs. `frecency::top_items(Some(name), limit)` reads them back,
with `name` the view's `NAME`, each by the key the tree gave it, and
`top_items(None, limit)` reads the rows of the result list. A key that
starts with `view:<name>:` belongs to the view `name`, so the prefix
`view:` is reserved: the host does not record a result row whose key
starts with it. The host adds frecency to the score of the rows of the
result list only. A view that ranks its own list adds the score of
`frecency::top_items` itself (see [`frecency`](#frecency)).

### A detail beside the list

`ui::list_with_detail(ui::ListWithDetail::new(list, detail))` puts a
`ui::List` at its share of the width (`share`: `ui::Share::Third`,
`TwoFifths`, the default, or `Half`) and gives the rest of the width and
the whole height to the detail of the selected row. The detail pane has the divider
to the list as its left border and no padding of its own. It clips, and
it stretches the one tree the view sends as `detail` across its width.
The view lays the detail out itself: the pane leaves the root's `grow`
and `min.height` as the view set them. A detail that fills the pane's
height sets `grow` to 1, and `min.height` to 0 so that a scroll area
inside it scrolls instead of the pane cutting it. While `detail` is
`None` the pane shows the detail placeholder, an outline of lines and
facts. The component marks nothing for the search field. A detail that
scrolls is marked by its author with `.scrolled_by_search_field()`, on
the detail's root when that is the scrolling `div`, or on the scroll area
a detail nests, as the one below does. Without a mark the field scrolls
nothing here, unless the list is marked `reading`.

A view loads its detail by subscribing to the selection:

```rust
fn subscriptions(&self) -> Vec<Sub<Msg>> {
    vec![Sub::selection()]
}

fn update(&mut self, _: &Notes, event: Event<Msg>) -> Cmd<Msg> {
    if let Event::Selected { key, .. } = event {
        self.shown = key.and_then(|key| self.notes.iter().find(|note| note.id == key).cloned());
    }
    Cmd::none()
}

fn view(&self) -> ui::Primitive<Msg> {
    let rows: Vec<_> = self.notes.iter().map(row).collect();
    let list = ui::List {
        size: ui::EntrySize::Double,
        ..ui::List::new("notes", "Notes", rows)
    };
    ui::list_with_detail(ui::ListWithDetail::new(
        list,
        self.shown.as_ref().map(detail),
    ))
}

/// Over the pane's whole height, the note's text in a scroll area marked
/// for Ctrl+D and Ctrl+U in the search field, and under it, out of
/// the scrolling, its facts.
fn detail(note: &Note) -> ui::Primitive<Msg> {
    let body = ui::Primitive::from(ui::primitives::MarkdownProps {
        source: ui::Block::sanitized(&note.body),
    });
    let content = ui::column(ui::Column {
        gap: 12.0,
        padding: ui::Edges::all(ui::DETAIL_PADDING),
        ..ui::Column::new(vec![body])
    });
    let facts = ui::facts(ui::Facts {
        layout: ui::FactsLayout::Cells,
        ..ui::Facts::new(vec![ui::Fact {
            label: "Changed".into(),
            value: ui::FactValue::Time {
                unix_seconds: note.changed,
            },
        }])
    });
    let mut detail = ui::column(ui::Column::new(vec![
        ui::scroll_area(note.id.as_str(), vec![content]).scrolled_by_search_field(),
        ui::horizontal_divider(),
        facts,
    ]));
    if let ui::Primitive::Div(div) = &mut detail {
        div.sizing.grow = 1.0;
        div.sizing.min.height = ui::Size::Points(0.0);
    }
    detail
}
```

`Event::Selected` arrives once the selection has rested for 50 ms, so
holding an arrow key loads one item, not one per row passed. It is also
the first event after the open, and one the host sends when a new tree
removed the selected key. `ui::DETAIL_PADDING` (16 points) is the room
the clipboard history leaves between its detail and the pane's edges.
The scroll area keyed by the note keeps its offset while the same note
is shown, and another note's detail starts at its top.

### Scroll areas, code, markdown and other components

- `ui::column(ui::Column::new(children))` stacks its children, each as
  wide as the column, `gap` points apart, inside `padding`, an
  `ui::Edges` of points; both start at 0.
- `ui::scroll_area(key, children)` is a column that takes the free height
  of its parent and scrolls vertically. It is the area Ctrl+D and Ctrl+U
  scroll by half its height while the search field has focus, once it is
  marked with `.scrolled_by_search_field()`. A scroll area is not marked
  by itself, so a view may hold several, and the keys scroll none of them
  until the author marks one. The view holds at most one marked `div` in
  its base layer and at most one inside an overlay, and the host refuses
  a second in the same layer. While a dialog shows, only the marked `div`
  inside the dialog scrolls from the field. The footer names the keys
  while the marked `div` holds more than it shows. Tab reaches every
  scroll area, and with focus on it the arrows scroll it
  by a line and PageUp and PageDown by its height. `key` keeps its offset
  from tree to tree; a new key starts at the top.
- The scrollbar of a scroll area, a list or a grid shows on hover only in
  the launcher, whatever the system's setting says: while the pointer is in
  the strip along the right edge, and it fades after it left. Wheel,
  trackpad and keys scroll without it. A `div` with overflow `scroll`
  keeps its bar always shown, in every window. A gadget cannot choose how
  a bar shows (todo
  `01M8XSVA1EHQ2PDZ4HD0T6N9CE-let-a-gadget-choose-how-the-scrollbar-of-its-scroll-views-shows.md`).
- What does not fit the view area and is not in a scroll area, a list or
  a grid is clipped at the area's bottom.
- `ui::code(ui::Code::new(key, text))` draws text in a monospaced face;
  `key` keeps its scroll offset, and the code has no label. Unwrapped,
  each line is a row of a list that scrolls sideways, so only
  the lines in view are drawn and a long text is cut into excerpts like
  any list. Its lines are read, not chosen: the search field's arrows and
  Return pass it by, it scrolls by pixels, not by whole rows, and Ctrl+D
  and Ctrl+U scroll it from the field when the view has no scroll area, by
  half its height. Wrapped (`wrap: true`), the text is one
  `text` as tall as its lines, which scrolls with what holds it, such as
  a scroll area.
- `ui::long_text(ui::LongText::new(key, text))` shows a text of many lines in
  the normal font; set `family: ui::tokens::Family::Mono` for the monospaced
  one. It is the list of lines of `code` without wrapping: each line is a
  row that scrolls sideways, only the lines in view are drawn, and the search
  field's arrows and Return pass it by, and it scrolls by pixels, not by
  whole rows. `LongText::new` takes a `Block`, which
  holds 128 000 characters at most. `ui::LongText::from_lines(key, lines)`
  takes one string a line, as a `Vec<String>` or a `ui::RowSource` that builds
  the lines of the range it is asked for, such as a log read from a file. Such
  a text has no bound: the 512 KiB of text per tree apply to the excerpt in
  view, not to the whole text. A line break inside a string is drawn as a
  space. A long text that wraps has no component, as a list's rows have one
  height.
- A `markdown` (`ui::primitives::MarkdownProps { source }`) is drawn from
  Torchsnap's own parse of the source, never from the source as written.
  A link opens when the gadget's `[permissions.opener]` schemes include
  its scheme and the host's link rule accepts it; otherwise it keeps its
  text without a target. The rule accepts a host of digits only as a
  dotted quad such as `192.168.1.1`: `127.1`, `0x7f.1` and `2130706433`
  are refused, because a URL parser reads them as other addresses than
  the text shows. Every link is a stop of Tab, in reading order, Return
  opens the focused one, and the footer shows "Opens <host>" for it. A
  tree opens at most 200 links; later links keep their text.
- `ui::group(title, children)` draws its children in a rounded,
  bordered body with a hairline between each two, under the title when
  it has one.
- `ui::horizontal_divider()` is a 1 point line across a column between
  two of its children, `ui::vertical_divider()` one as high as a line of
  body text between two children of a row; `ui::spacer()` pushes what
  follows it to the end of its parent.
- `ui::facts(ui::Facts)` lists `ui::Fact`s, each a label and a text or a
  relative time. `ui::Facts::new(facts)` lays them out as rows in the base
  size, and the fields `layout` and `size` change that.
  `ui::FactsLayout::Rows` is a column of labels
  beside a column of values, so that the values start at one x position
  whatever the width of the labels, or `Cells`, cells of a label over its
  value, as many to a line as fit. `size` is the `ui::tokens::TextSize` of
  the text: in rows label and value take it, in cells the value takes it
  and the label is one step smaller. A view keeps `TextSize::Base`; the
  statistics of a settings page set `ui::STATS_TEXT_SIZE`, the size of a
  settings row's secondary line. The two columns of rows hold every label, then every
  value, so a screen reader reads all labels before the values.
- `ui::status_line(text)` is a line of quiet status text, such as "3
  items, updated just now". Like `ui::facts` it has no padding: the view
  or the container that shows it places it, for example in a
  `ui::Column` with side padding.
- `ui::badge(label, scale)` is a short label on a faint fill of a colour
  scale (`ui::tokens::Scale`).
- `ui::progress(label, fraction)` is a track filled to `fraction`, or
  without one a bar that slides along it; `ui::spinner()` is the turning
  arrows of a task under way.
- `ui::placeholder_rows`, `placeholder_entry`, `placeholder_cell`,
  `placeholder_block` and `placeholder_detail` stand in for content on
  its way. They show after 150 ms and pulse; under the system's Reduce
  Motion setting they stand still.

### Keys and tab stops

An actionable (`ui::primitives::ActionableProps`) makes its subtree one
entry with a key, a screen reader label and actions in the slots of
[Slots](#slots); list entries, buttons and an empty state with actions
are actionables. The host handles the click, Return and focus. An
actionable inside an actionable is refused, as a click would run both.

An actionable can carry a `query_preview`, one line of text (`ui::Line`). While
the user has moved the selection onto the entry, with the arrows or the pointer,
the launcher's search field shows that text in place of the query, with the
cursor at its end. The view hears nothing: its query stays what it was, and the
highlights follow it. The first edit makes the shown text the field's text and
sends one `query-changed` with the edited text, so typing continues after the
preview. A cursor key adopts the text without a new search. The entry a new
query selects by itself shows no preview, so the first cell of an emoji search
does not cover what the user typed. Escape shows the query again, and
the next press does what it does without a preview. The calculator's history
rows carry their expression, and the emoji picker's cells their shortcode.

`ui::button(ui::Button { .. })` is an actionable around a label:
`ui::Button::new(key, label, actions)` is an outline button of the
regular size, and `kind` (`Quiet`, `Outline` or `Filled(scale)`, where
`Filled(Accent)` is the one action a view suggests and `Filled(Danger)` one
that cannot be undone), `size`, `icon` and `disabled` change it. A disabled
actionable runs none of its actions, by click, Return or slot key, and
the footer names none; Tab and the arrows pass a disabled button, and a
tabgroup whose buttons are all disabled is no stop until one is enabled
again. A disabled row of a list stays selectable.

Tab moves between the view's stops in tree order: a lone actionable, a
tabgroup, a list or grid, a scrolling `div` and each markdown link. A
tabgroup (`ui::primitives::TabgroupProps`) makes the actionables inside
it one stop, inside which the arrows move the selection: members in one
column take Up and Down, members in one row Left and Right, others all
four. `initial` names the member it selects first and after a query
change; `active` marks the group that takes the search field's arrows,
as the `active` field of `ui::List` and `ui::Grid` marks a list or grid.
Without `active`, the first tabgroup, list or grid in tree order takes
them; a lone actionable and code never do. Once Tab has put the focus on
another tabgroup, list or grid, the keys, the footer and
`Event::Selected` go by that stop's selection.

```rust
fn toolbar() -> ui::Primitive<Msg> {
    let new = ui::button(ui::Button {
        kind: ui::ButtonKind::Filled(ui::tokens::Scale::Accent),
        ..ui::Button::new("new", "New Note", Actions::new().primary("New Note", Msg::New))
    });
    let retry = ui::button(ui::Button::new(
        "retry",
        "Retry",
        Actions::new().primary("Retry", Msg::Retry),
    ));
    ui::Primitive::from(ui::primitives::TabgroupProps {
        key: "toolbar".into(),
        active: false,
        initial: None,
        child: ui::column(ui::Column {
            gap: 8.0,
            ..ui::Column::new(vec![new, retry])
        }),
    })
}
```

A tabgroup without actionables, a tabgroup inside a tabgroup and an
`initial` that names no member are refused; disabled buttons count, so a
tree stays valid while its buttons turn disabled.

`ui::dialog(ui::Dialog { .. })` is a modal dialog over the view, an
`overlay` whose frame the host draws: a `tone` (a colour scale), an
optional icon, a title, an optional message, a `confirm` action and an
optional `cancel` action, each a label and a message.
`ui::Dialog::new(key, tone, title, confirm)` has no icon, message or
cancel. Return runs
confirm; Escape sends the cancel message, or the confirm message for a
dialog without cancel, which only informs, wherever the focus is. The
selections behind the dialog stay, so after Cancel the list is where it
was, and VoiceOver reads only the dialog while it shows. A Return or
Space held down presses no button of the dialog, so the Return that ran
the action that showed it does not also confirm it. A view shows the dialog by
putting it in its tree, and a tree holds one at a time:

```rust
fn ask(view: &NotesView, list: ui::Primitive<Msg>) -> ui::Primitive<Msg> {
    if !view.asking {
        return list;
    }
    let keep = ui::DialogAction {
        label: "Keep".into(),
        message: Msg::Keep,
    };
    let dialog = ui::dialog(ui::Dialog {
        icon: Some(Icon::HeroIcon("exclamation-triangle".into())),
        message: Some(ui::Block::sanitized("The note has changes that are not saved.")),
        cancel: Some(ui::DialogAction {
            label: "Discard".into(),
            message: Msg::Discard,
        }),
        ..ui::Dialog::new("unsaved", ui::tokens::Scale::Warning, "Keep the draft?", keep)
    });
    ui::column(ui::Column::new(vec![list, dialog]))
}
```

The dialog darkens the launcher's whole card, search row and footer
included, and stands centred on it.

### Images

An `image` (`ui::primitives::ImageProps`) draws a picture from a
`source`:

- `ImageSource::Asset(path)`: a file of the gadget's package, by its path
  inside the package.
- `ImageSource::Key(key)`: bytes the view gives under a key of its choice.
  The SDK asks `View::image(key)` for the bytes of each key the tree names
  that the host does not hold yet and sends them once per session.
  A key's picture is the newest bytes sent under it. If the SDK sends
  other bytes under a key the host holds, the new bytes replace the old
  ones and the view shows the new picture. The host writes a `gadget.ui`
  warn record naming the key, once per key and session. A new key for
  each picture is better practice, as a key whose picture changes is
  decoded again.

`alt` is `Alt::Text(line)`, or `Alt::Decorative` for a picture that adds
nothing the text around it does not say. `fit` is `ImageFit::Contain`
(the whole picture inside the box, the default) or `Cover` (the box
filled, cropped around the middle).

```rust
fn picture(key: &str) -> ui::Primitive<Msg> {
    ui::Primitive::from(ui::primitives::ImageProps {
        source: ui::primitives::ImageSource::Key(key.into()),
        alt: ui::primitives::Alt::Text("A sunset over the bay".into()),
        fit: ui::tokens::ImageFit::Cover,
    })
}
```

An image fills the box its parent gives it, so a view sizes it with the
`div` around it, such as a `div` of the full width with an `aspect`
(width over height) that sets its height. While the picture is on its
way the box shows the placeholder fill, which pulses after 150 ms; a
picture that does not come, such as one whose bytes the view never gave
or that does not decode, keeps it, still.

| Limit | Value |
|---|---|
| One image's bytes | 8 MiB (`MAX_IMAGE_BYTES`). A longer one is never sent, shows the placeholder, and the SDK writes a warn record. |
| Bytes the host keeps per session | 32 MiB (`MAX_LIVE_IMAGE_BYTES`), the bytes of every key the trees from the shown one to the newest name. A key that does not fit stays unsent, and a later call sends it when it fits. |
| Images per tree | 256. A tree with more is refused. |
| A raster picture's size | 4 096 pixels a side and 64 MiB to decode, host limits checked from the file's header. |
| Decoded pictures per gadget | 64 MiB held for drawing, and 32 million decoded pixels a second. |

The SDK sends the bytes of the items in view first, then those below
them, then those above, and forgets a key when no tree names it any more.
A view that names a key `View::image` gives no bytes for shows the
placeholder, and the SDK writes a warn record once.

### When pictures do not show

All pictures of a gadget (icons, view images) and of a website decode on
one pool of three threads shared by the whole app. A gadget has at most
two decodes in flight on it, a website one. A queue of at most 8 waits per
source, and the pool holds at most 64 jobs in all; a picture the pool
refuses is asked for again once a place frees or when the view sends its
next tree.

A decode counts as hung after it has itself run for 15 seconds. The time
it waited for its place does not count, so a slow first icon on a busy
machine is not the rule at work. The pool then gives the thread's turn
to others and starts another thread in its place, for at most 6 hung
decodes in all. What happens to the gadget:

- One hung decode: the gadget goes on with the other place. Its card in
  Settings shows the `Pictures` note "A picture has been decoding for
  over 15 seconds. Until it ends, the gadget's pictures decode one at a
  time." and its console gets one warning.
- Two hung decodes: the gadget gets no pictures until one of them ends
  or the gadget is turned off and on. The note reads "Two pictures have
  been decoding for over 15 seconds. The gadget gets no pictures until
  one of them ends or you turn the gadget off and on."
- When the last hung decode ends, the note goes and the console gets
  "The pictures that were decoding for over 15 seconds have ended."

Other gadgets and websites keep their pictures. A gadget whose pictures
all fall back should look for one picture that makes the decoder hang.

---

## Effects

An effect is something a gadget asks the host to do. The effect
constructors on `Cmd` are `dismiss`, `close_view`, `open_view`,
`open_settings`, `show_message`, `set_query`, `select`,
`rerun_query`, `report_problem`, `clear_problem` and `extension`;
`task`, `run` and `cancel` start and stop [tasks](#work-that-takes-time),
and `Cmd::batch` puts several commands together, their effects in order.

The host judges each effect on its own. It knows no `extension`, so it
drops every one and keeps the other effects of the call. One warn record
per call gives the count of the dropped effects and the first kind. A
gadget that asks for `copy` and `dismiss` beside an extension still gets
both.

What the host honours depends on where the call came from (ADR 0044):

| Entry point | Effects the host honours |
|---|---|
| An action on a row or an inline view (`GadgetEvent::Msg`) | `dismiss`, `open-view`, `open-settings`, `show-message`, `rerun-query`, `report-problem`, `clear-problem` |
| A global shortcut | `open-view`, `open-settings`, `rerun-query`, `report-problem`, `clear-problem` |
| A settings page action | `show-message` (the action's failure), `rerun-query`, `report-problem`, `clear-problem`; `open-settings` does nothing |
| `start`, a setting change, a timer | `rerun-query`, `report-problem`, `clear-problem` |
| The message of a task | `rerun-query`, `report-problem`, `clear-problem`, and `dismiss` and `show-message` while the user action the task descends from is recent |
| A view's call | see [What a view's calls may ask for](#what-a-views-calls-may-ask-for) |
| `query` | none |

At these gadget-scope entry points `close-view`, `set-query`, `select` and
`extension` are dropped. A view's calls honour `close-view`, `set-query` and
`select` (see [What a view's calls may ask for](#what-a-views-calls-may-ask-for)).
An effect that its entry point does not honour is dropped
with one warn record per kind (`gadget.effect`) naming the effect and
the entry point.

A view gets at most one footer line per 2 seconds, its failures
included, so a view that sets a line on every keystroke does not make
the footer flicker. A `show-message` held back that way writes a warning
(`gadget.lane`) with its text, at most one per 2 seconds; the next one,
or one when the view ends, says how many more were held back meanwhile.

`rerun_query`, `report_problem` and `clear_problem` are described
under [Work that takes time](#work-that-takes-time), the settings page
action under [Settings page](#settings-page).

A shortcut has no open launcher: `open-settings` opens the gadget's
section in Settings, and `open-view` shows the launcher on the view, with
the request's argument and query; Escape on its empty field closes the
launcher. A view the gadget holds a prefix for opens as if the prefix
and the query were typed, and Escape treats them as typed text: by
default it clears the field and closes the view, and the next Escape
closes the launcher.

---

## Work that takes time

No gadget export waits. Each call answers at once and may start a
**task**: a future that runs inside the gadget and awaits requests the
host runs for it (ADR 0044). The pattern for work that takes time is a
task, a message and a rerun: the task does the work and returns a
message, `update` stores what the message carries, and
`Cmd::rerun_query()` asks the launcher to search again, so `query`
answers from the new state.

```rust
/// The task that waits for `SETTLE_DELAY` and reports `query`.
fn settle(query: &str) -> Cmd<Command> {
    let query = query.to_owned();
    Cmd::task("settle", async move {
        if let Err(refusal) = time::sleep(SETTLE_DELAY).await {
            warn!("the settle timer did not run: {refusal:?}");
        }
        Command::Settled(query)
    })
}

// In `update`:
GadgetEvent::Msg(Command::Settled(query)) => {
    self.settled = Some(query);
    Cmd::rerun_query()
}
```

### Starting and stopping tasks

- `Cmd::task(key, future)` runs `future` and delivers its output to
  `update` as `GadgetEvent::Msg`, in a later call.
- `Cmd::run(key, future)` runs a future whose output is
  `Result<(), String>` and delivers no message, for work whose result
  lands in a service such as rows stored in SQL. An `Err` is a warn
  record naming `key`.
- `Cmd::cancel(key)` stops the task under `key`. Nothing happens when
  none runs.

A task started under the key of a running one replaces it: the old task
is dropped, which cancels the request it waited on. The template's
settle task restarts on every keystroke this way, so only the query the
user stopped at settles. When a task must not restart on every
keystroke, guard it with a field: open-url keeps the domain its lookup
runs for in a `RefCell` and starts no second lookup for it.

A task owns what it needs and holds no borrow of the gadget's state:
move the values in and return a message. Tasks are not `Send`; a
component has one thread. A task is cancelled when it is dropped: by a
replacement, by `Cmd::cancel` or when the gadget is turned off. A panic
in a task is a [crash](#crashes).

`time::now_unix_ms()` and `time::now_unix_seconds()` read the clock as an
`i64` count since the Unix epoch. They wait for nothing and need no
permission. A clock set before 1970 reads as 0. They are UTC: the
component has no time zone. `time::local_now()` asks the host for the
time with the offset of its time zone from UTC at that instant, so the
local date and time of day are `unix_seconds + utc_offset_seconds`
(see [`platform`](#platform)).

### What a task can await

| Function | Waits for | Needs |
|---|---|---|
| `http::fetch(request)` | An HTTP response | `[permissions.http]` |
| `command::run(binary)...output()` | A command's result | `[[permissions.command]]` |
| `website_metadata::lookup(domain)` | A site's title, description and favicon, fetched when the cache has none | `[permissions] website-metadata = true` |
| `time::sleep(duration)` | A timer | nothing |

Each returns `Result<T, RequestError<E>>`. `RequestError::Rejected(why)`
means the host did not start the request, and `why` is a `StartError`:
`Denied` (an origin off the allowed list, a private address,
a command no rule accepts, or an argument, working directory, variable
or stdin the rule does not allow), `InvalidArgument` (a
URL, a method or a domain that does not parse), `Busy` (a cap is
reached, the gadget is being turned off or the owning view is closed),
`NotInCall` (the call is not one a request may start from) or `Other`.
`RequestError::Failed(e)` carries the service's own error, and
`RequestError::Lost` says the request finished but the host kept no
outcome for it. `RequestError` and `StartError` can grow, so a `match`
ends in a `_` arm. Dropping the future before it finishes cancels the request.

The host caps the requests of one gadget:

- 4 running and 32 waiting HTTP, command and website-metadata requests,
  counted over the gadget scope and every open view together. A request
  that waits for a slot and is cancelled ends at once, and an outcome the
  gadget has not taken yet still holds its place.
- 16 sleeps for the gadget scope and 16 for each open view; a sleep lasts
  at least 50 ms and runs once (a timer that repeats is a
  [subscription](#timers)).
- An HTTP request without its own timeout gets 10 seconds, one with a
  timeout of its own at most 5 minutes, and a response is capped at
  16 MiB.
- Outcomes the gadget has not taken yet are capped at 32 MiB.

Local services stay synchronous calls: a settings read, a SQL statement,
a clipboard write, an asset read and a file read return at once.

### Effects of a task's message

The message of a task reaches `update` like any other, and its `Cmd`
honours `rerun_query`, `report_problem` and `clear_problem`. A task
that descends from
a user action (a row action or a shortcut) inherits the number of that
key press. Until 30 minutes after the key press, the message of such a
task may also `dismiss` the launcher or `show_message` a line, which the
launcher shows in its footer headed by the gadget's name. The launcher
acts on them only while it is shown and the user has done nothing in it
since (a typed character, a moved selection, another action). A sleep, a
timer or a setting change breaks that chain: a task after one of them
can no longer dismiss or show a line (ADR 0044).

### Running the query again

`Cmd::rerun_query()` runs the gadget's `query` again with the query
of its last keystroke. Its rows replace the ones the gadget sent
before, and its inline view replaces the gadget's earlier one or, when
the answer has none, takes it back. The catalog is not matched again. A
gadget reruns at most once per 250 ms; an ask inside that window runs
at its end. A rerun does not run while the gadget answers a keystroke,
and it is dropped when a newer search began, the gadget is off or the
search ended. When a rerun changes the selected row or the selected
inline view, an Enter or slot key within 400 ms is dropped and the
footer says "Changed, press again".

### Reporting a problem

`Cmd::report_problem(text)` is for a failure after `start` that the user
should see, such as a daemon that stopped answering. Settings show it on
the gadget's card on the Gadgets page and on the gadget's own page as
"The gadget reported a problem: <text>". The text is cleaned and cut at
500 characters, and a blank one reads "The gadget did not say what is
wrong". The note stays until the gadget clears it, is turned off,
crashes or starts again.

`Cmd::clear_problem()` removes the note once the problem is solved, and
does nothing when none is shown. It does not remove a crash or a failed
start. Effects apply in order, so a report followed by a clear leaves no
note and a clear followed by a report leaves the report. bangs reports a
failed "Refresh bang database" and clears it when a later refresh
succeeds.

### Long work in chunks: jobs

Work that takes longer than a call may, such as filling a table from a
large file, runs as a **job**: a task that does a small chunk, pauses so
that a keystroke is answered, and goes on (ADR 0060). The SDK's `jobs`
module writes that loop once. A job is a type with two plain functions.
A step is not `async`, so it cannot hold a transaction across an await.

```rust
use torchsnap_gadget_sdk::jobs::{self, Budget, Job, JobError, JobOptions, Progress, Step, Tx};

#[derive(Serialize, Deserialize)]
struct Cursor {
    next: i64,
    last: i64,
}

struct Numbering;

impl Job for Numbering {
    const KEY: &'static str = "numbering";
    type Checkpoint = Cursor;

    fn step(cursor: &mut Cursor, tx: &Tx<'_>, budget: &Budget) -> Result<Step, JobError> {
        while !budget.spent() && cursor.next <= cursor.last {
            tx.execute("INSERT INTO numbers (n) VALUES (?1)", &[cursor.next.into()])?;
            cursor.next += 1;
        }
        if cursor.next > cursor.last {
            return Ok(Step::Done);
        }
        Ok(Step::More(Progress {
            done: cursor.next as u64,
            total: Some(cursor.last as u64),
            detail: Some(format!("{} numbers", cursor.next)),
        }))
    }

    fn clean_up(cursor: &mut Cursor, tx: &Tx<'_>, _: &Budget, _why: &jobs::EndReason)
        -> Result<Step, JobError>
    {
        tx.execute("DELETE FROM numbers WHERE n < ?1", &[cursor.next.into()])?;
        Ok(Step::Done)
    }
}

// In `update`, from a gadget-scope event:
//   jobs::start::<Numbering, Msg>(Cursor { next: 1, last: 1_000_000 }, options())
```

**One chunk.** The driver begins a transaction (`immediate`), calls
`step` with it, writes the checkpoint and the status row into the same
transaction, commits, tells the views and sleeps for the pause. A
step that returns an error, or a chunk that fails to commit, rolls back as
a whole. `clean_up` then runs in chunks of its own until it returns
`Step::Done`, and it gets the checkpoint of the last committed chunk, not
the half changed one the step left. A job with nothing to undo leaves
`clean_up` out.

**Keep each unit small.** `Budget::spent()` is the only way a step knows it
should stop, and the driver cannot interrupt a statement or a decode that
runs. A step ends one unit of work after its slice, so a unit of 80 ms
makes a chunk of 180 ms. Measure the longest step with real data. The
slice defaults to 100 ms and the pause to 50 ms (`JobOptions::slice`,
`JobOptions::pause`). A call from a view waits for the chunk that runs,
so the slice is what the job adds to a keystroke.

**Starting, cancelling, resuming.**

- `jobs::start::<J, M>(checkpoint, options)` returns a `Cmd` for the
  gadget's `start` or `update`. The first chunk runs in that call. A view's
  tasks end with its session, so start a job from the gadget, never from a
  view. A start first undoes what an earlier run of the job left, with
  `EndReason::Cancelled`, so it also replaces a run that goes on.
- `jobs::cancel::<J, M>()` asks the job to stop. The driver reads the
  request before its next chunk, at most one pause later, and runs
  `clean_up` to its end. This differs from `Cmd::cancel(J::KEY)`, which
  drops the task and runs no clean-up.
- `jobs::resume::<J, M>(Resume::retry_once(), options)` goes in the gadget's
  `start`. It continues a job that a stop of the gadget cut, from the last
  committed chunk. When the gadget stopped again at the same checkpoint
  more often than the policy allows (`Resume::retries(n)`), the job is
  cleaned up as `EndReason::Interrupted { attempts }`. A resume that
  commits a chunk starts the count again, so a crash that comes back
  after each restart ends the job instead of looping.
- `JobOptions::on_end(Msg::JobEnded)` delivers a `JobOutcome` to `update`
  when the job has ended, and `JobOptions::notify_view::<MyView>(|| ViewMsg::Refresh)`
  notifies every open session of the view after each chunk. Without
  `on_end`, a failure is a warn record naming the job's key.

**Showing it.** `jobs::status::<J>()` reads the job's status row for a view:
the phase (`Running`, `CleaningUp`, `Done` or `Ended` with its reason),
the progress of the last committed chunk, the attempts and the times.
`jobs::progress_card(&status, Msg::Retry)` builds a column from the kit's
`progress` (filled to `done` of `total` when the total is known, sliding
when it is not), a line with the `detail` and, for a failed or interrupted
job, the reason and a Retry button that sends the message you gave. The
button is an actionable, so show the card in a view or on the settings
page, not in an inline view, whose content is display-only.

**The status table.** The first chunk creates `_torchsnap_jobs` in the
gadget's database with `CREATE TABLE IF NOT EXISTS`, with one row for each
job key that holds the checkpoint as JSON and the status. The prefix
`_torchsnap_` belongs to the SDK. A gadget that starts jobs needs
`[storage.sql]`. Without a database the job ends as failed with the
database's error and nothing resumes. A change to the shape of a
checkpoint that an old value does not satisfy ends an interrupted job as
failed when the gadget starts.

**Testing.** The job's step is a plain function, so a test calls it
with a `Budget` and the SQL fake, and the tests of a gadget run the whole
loop:

- `Fakes::clock_step(Duration::from_millis(10))` moves the monotonic clock
  (`time::Instant`) with each reading, so a slice of 100 ms allows a known
  number of units. `Fakes::advance_clock(duration)` moves it by hand, and
  `elapse` moves it along with the test's clock.
- `testing::run_job::<Gadget, Job>(&mut gadget, max_chunks)` lets the
  pause run out chunk by chunk and returns how many chunks ran.
- `testing::restart(&mut gadget)` stops the gadget between two chunks and
  starts it again, which calls the gadget's `resume`.

---

## Timers

`subscriptions(&self) -> Vec<Sub<Msg>>` says what the gadget listens to,
one `Sub` per subscription. The SDK asks for the whole list after every
call, so a timer runs while it is in the list and stops when it leaves it.
An empty list listens to nothing.

```rust
fn subscriptions(&self) -> Vec<Sub<Command>> {
    if self.polling {
        vec![Sub::every("poll", Duration::from_secs(5), Command::Poll).exactly()]
    } else {
        Vec::new()
    }
}
```

`Sub::every(key, interval, msg)` delivers a copy of `msg` (so `Msg` is
`Clone` here) to `update` as `GadgetEvent::Msg` every `interval`, on fixed
points of the wall clock that the host computes from the gadget id and the
key (see [Periodic work](#periodic-work)). `.exactly()` counts the interval
from the start of the timer instead, as the poll above does: a short poll
in an open view wants its ticks evenly spaced. A timer that stays in the
list with the same interval and the same placement keeps its phase. A shorter interval than 50 ms runs at
50 ms, a longer one than `u32::MAX` milliseconds (about 49.7 days) is cut
to it, a gadget keeps at most 16 timers (the host drops the rest with a
warn record), and of two timers with the same key the
first counts. Several timers are several entries of the list:

```rust
fn subscriptions(&self) -> Vec<Sub<Command>> {
    vec![
        Sub::every("heartbeat", Duration::from_secs(5 * 60), Command::Heartbeat),
        Sub::every("trim-log", Duration::from_secs(30 * 60), Command::TrimLog)
            .soon_after_start(),
    ]
}
```

A tick carries no user action, so its `Cmd` honours `rerun_query`,
`report_problem` and `clear_problem` only.

`Sub::selection` and `Sub::setting` have no effect at gadget scope; the
host drops them with a warn record.

---

## Settings page

A gadget with settings declares a page in `manifest.toml`, and the
host draws it (ADR 0015). The page is a list of sections, each with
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
id = "stats"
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
| `stats` | `label`, `id`, `refresh` (shows a button that loads the rows again) |
| `view` | `view` (the name of one of the gadget's views), `label` (a heading row above the view, none when omitted) |
| `action` | `label`, `description`, `id`, `button` (the caption of the button, "Run" when omitted), `style` (`normal` or `destructive`), `confirm` (a question asked before the action runs) |
| `note` | `text`, `link = { label, url }` (`http` or `https`) |

`enabled-when` is one table or an array of tables. Each table has a
`key` and exactly one of `is` and `is-not`, with a boolean, number or
string. The item is enabled only while all conditions hold:

```toml
enabled-when = { key = "history_enabled", is = true }
```

A slider or number whose default is a TOML integer stores integers.

#### Rules the host checks

A manifest that breaks one of these fails to parse. The message names the
section and the item, for example `section 2 "History", item 1 (slider
"retention_days")`, and reports the first problem found.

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
  an `http` or `https` URL with a host. The host draws the link in the
  accent colour, underlined and with an icon that leaves the window.
- `stats` and `action`: `id` is not empty and uses lowercase letters,
  digits and hyphens between them, as the ids of shortcuts
  and views do, and no id is used twice on the page, whether by two
  `stats` items, two `action` items or one of each.
- `view`: `view` uses the same characters as an id, and no view shows
  twice on one page. The manifest cannot know the gadget's views, so the
  page checks the name when it opens the view (see Views on the page),
  and the SDK's test harness checks it when a test starts the gadget.

#### Statistics and actions

A `stats` item's `id` names the rows the gadget answers in
`Gadget::stats(&self, request)`; `request.item` is that id. The answer is
a `StatsReply`, built row by row; the value is text the gadget formats,
and the SDK sends the rows as the kit's `facts` laid out in rows, the
labels in one column and the values in the next, each label and value
cleaned and cut to a line and set in `ui::STATS_TEXT_SIZE`. `Err(text)`
shows as the item's error. The default answers every item with the
error `gadget has no statistics: <item>`, and
`StatsReply::unknown_item(item)` gives a gadget's own fall-through arm the
same error:

```rust
fn stats(&self, request: &StatsRequest) -> Result<StatsReply, String> {
    match request.item.as_str() {
        "stats" => Ok(StatsReply::new().row("History entries", count()?.to_string())),
        other => StatsReply::unknown_item(other),
    }
}
```

An `action` item reaches `update` as `GadgetEvent::SettingsAction(id)`,
where `id` is the item's `id`. Where the item sets `confirm`,
the page asks the question first. An action that worked returns
`Cmd::none()`. An action that failed returns `Cmd::show_message(text)`:
the page shows the text as a red error under the item until the action
runs again. A blank text shows "The settings action failed", and of
several messages the first counts. A settings action also honours
`rerun_query`, `report_problem` and `clear_problem`; `open_settings`
does nothing, since the user is in Settings. A gadget cannot show a
success text on the page.

```rust
GadgetEvent::SettingsAction(action) => match action.as_str() {
    "clear-history" => match clear_history() {
        Ok(()) => Cmd::none(),
        Err(failure) => Cmd::show_message(failure),
    },
    other => Cmd::show_message(format!("unknown settings action: {other}")),
},
```

An action whose work waits returns at once and runs the work in a task.
bangs' "Refresh bang database" does: its `Cmd::task` downloads the list,
and the task's message reports a failure with `Cmd::report_problem`,
not as an error on the page, and clears it with `Cmd::clear_problem`
when a refresh succeeds.

The settings window gives a `stats` or `action` call 10 seconds. After
that the item shows "The gadget did not answer in time".

#### Views on the page

A `view` item shows the tree of one of the gadget's
[views](#views). The page opens a session for each `view` item while it
is shown and the gadget is enabled, and ends it when the page is left or
the gadget is turned off. The view is opened with an empty query and
`OpenRequest::surface` set to `Surface::Settings`, and it opens beside the
view the launcher may show: the gadget holds one launcher session and one
settings session per `view` item, at most 8 sessions in all. A view
used only on the page declares no `PREFIX`, so typing never routes to it.

```toml
[[settings-page.section]]
title = "Tools"
[[settings-page.section.item]]
type = "view"
view = "tools"
```

What the page does with the view:

- The buttons of the tree reach the view as its own messages
  (`Event::Msg`), as in the launcher. They are not settings actions, so
  `GadgetEvent::SettingsAction` is for the `action` items only.
- The host checks the tree by the rules of a launcher view's tree. It
  also refuses a `virtual_list`, a `virtual_grid`, a scrolling `div` and
  an `overlay`, each with a reason in the gadget's console. The
  primitives have no input, so a tree cannot hold one.
- Of a call's effects the host honours `show_message`, which the page
  shows under the item and fades like the message of an action, and
  `rerun_query`,
  `report_problem` and `clear_problem`. It drops every other effect and
  names it in the console.
- A tree the host refuses, or an error the view returns, shows under the
  item in red and leaves the last good tree on screen. A view that
  fails to open, a name the gadget has no view for and a session that
  ends (the gadget crashed or was turned off) show their reason in place
  of the tree.
- Tab moves through the view's tab stops among the page's own controls.
  The arrows move the selection inside the focused tab group, and Return
  or Space runs the primary action of what it has selected. A focused
  markdown link opens on Return.
- The view is not told where its selection rests, and the page applies
  no dwell and asks for no confirmation of an action the view marks
  destructive.
- The page loads no pictures for a view: its `image` nodes and picture
  icons stay unloaded.

#### When a change is written

An edit in the page shows at once. The host writes it to the settings
file after 150 ms in which no setting changed. Changes in that time share
one write, and a setting that changed several times, such as a slider
being dragged, is written once with its last value. The write also starts
when a window closes, and a quit writes what is still waiting before the
app exits. `GadgetEvent::SettingChanged` reaches the gadget after the write.

Besides the settings page, a gadget shows its UI as an
[inline view](#inline-view) and as [views](#views), trees of primitives
the host draws. The `[frontend]` tables have no effect (see
[`[frontend]`](#frontend-ignored)); delete them.

---

## Periodic work

WASM has no thread support, so a gadget cannot run its own clock. It asks
the host for a [timer](#timers) in `subscriptions` and does the work when
the timer's message reaches `update`. The calculator's retention cleanup
runs every 30 minutes:

```rust
fn subscriptions(&self) -> Vec<Sub<Command>> {
    vec![
        Sub::every(
            "retention-cleanup",
            Duration::from_secs(30 * 60),
            Command::CleanUp,
        )
        .soon_after_start(),
    ]
}
```

```rust
GadgetEvent::Msg(Command::CleanUp) => {
    if let Err(failure) = cleanup_expired_history(self.retention_days) {
        error!("{failure}");
    }
    Cmd::none()
}
```

A manifest with a `[schedules]` table or a `[[tasks]]` array is refused:
"`[schedules]` and `[[tasks]]` are gone from the manifest: a gadget does
periodic work with `Sub::every` in its `subscriptions`" (ADR 0056).

### Where the ticks fall

`Sub::every` spreads. The host runs the timer on fixed points of the wall
clock, `k * interval + offset`, where the offset is a hash of the gadget id
and the timer key spread over one interval. The same timer has the same
offset after every restart, and two timers with the same interval, in one
gadget or in two, have different ones, so recurring work does not run all at
once. The host draws nothing at random (ADR 0056).

- **`.soon_after_start()`** adds a first tick 1 to 10 minutes after the
  timer started, at a place in that window the host takes from the same
  hash. The window is cut to the interval. Use it for retention work, so
  that history which outgrew its period while the app was off does not wait
  for the first slot. The first slot can fall a few minutes after that early
  tick, so the work can run twice in a short time: keep it idempotent. Without it, the first tick is the first slot after
  the start, which is less than one interval away.
- **`.exactly()`** counts the interval from the moment the timer started,
  with no offset, as timers did before 0.12. It is for the exception: a
  clock face in a view that must tick on the second, or a short poll in an
  open view. Everything else leaves it out. `.soon_after_start()` has no
  effect on an exact timer.

Both apply to every timer of the `Sub` they are called on.

Semantics:

- **A timer fires while the gadget is on**, with no view open and the
  launcher hidden.
- **A Mac that slept runs the work at the next slot after it woke.** The
  slots hang on the wall clock, so the missed ones are not made up and do not
  run in a burst. An exact timer counts awake time only, as before.
- **A tick cannot ask the launcher for anything.** Its `Cmd` honours
  `rerun_query`, `report_problem` and `clear_problem` only, so the gadget
  logs a failure itself with `error!`. A failure does not turn the gadget
  off.
- **Missed ticks across restarts are not made up.**
- **A time of day is the gadget's own computation.** A gadget that wants
  "at 03:00" returns a subscription whose interval runs to the next 03:00
  and returns it again after each tick, or asks for `start-sleep`.
- **One at a time.** A tick is one event of the gadget's lane. Ticks
  that wait together run in one `update` call, and the gadget's calls on
  its lane run one at a time (ADR 0044).

A gadget that keeps rows should delete them in a timer of its own, as the
template does: its `trim-log` timer keeps the newest 100 rows of
`enable_log`. A cleanup that deletes many rows can call
`sql_storage::connection().vacuum()` afterwards, as the calculator does at
500 rows, so the file shrinks.

---

## Testing a gadget

With the SDK's `testing` feature on (in `[dev-dependencies]`, see
[`Cargo.toml`](#cargotoml)), a gadget's tests run on the host target.
The SDK answers every host service from native fakes, and the drivers in
`torchsnap_gadget_sdk::testing` call the gadget the way the host does.
The template's `tests` module shows each of them.

`gadgets/.cargo/config.toml` makes `wasm32-wasip2` the default target of
the gadget workspace, so a plain `cargo test` there builds the tests for
WebAssembly and runs none of them. `just test-gadget <your-id>` runs the
tests of one gadget on the host target; further arguments go to
`cargo test`, such as a test name to filter by. It runs, from
`gadgets/`:

```sh
cargo test --manifest-path mygadget/Cargo.toml --target "$(rustc -vV | sed -n 's|host: ||p')"
```

`just test-gadgets` runs the tests of every crate of the workspace the
same way.

```rust
use torchsnap_gadget_sdk::testing::{self, Fakes, Opened};

#[test]
fn opening_a_url_asks_the_opener_and_dismisses() {
    let mut gadget = testing::start::<TemplatePlugin>().expect("the template starts");
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::OpenUrl("https://example.com".into())),
    );
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(Fakes::current().opened(), [Opened::Url("https://example.com".into())]);
}
```

### Starting

`testing::start::<G>()` starts the gadget on fresh fakes. It reads the
`manifest.toml` of the crate under test with the host's own parse:
`[settings]` seeds the settings fake, the `[storage.sql]` migrations run
in order on an in-memory SQLite database, and the manifest's grants
limit the fakes as the host would (an opener scheme or an HTTP origin
the manifest does not grant is refused). It fails where the host
refuses the manifest, for any of the rules under
[Manifest](#manifest-manifesttoml), with the host's text:

```text
the host refuses /path/to/gadget/manifest.toml: `[schedules]` and `[[tasks]]` are gone from the manifest: ...
```

After the manifest path comes the line the Gadgets page shows. A TOML
error's line says only where, so the lines below it say what is wrong.
A gadget built for another gadget API fails with the host's version
message. A key the host does not read prints the host's
warning to the test's output, and the test goes on. For a gadget that
`gadgets/bundled.toml` lists, the start also fails when `PREFIXES`
differs from its entry in the `[prefixes]` table. `start_with(|fakes| ..)` seeds the fakes before the gadget
starts, `start_from(dir)` and `start_from_with(dir, ..)` take another
manifest directory, and `restart(&mut gadget)` stops the gadget and
starts a new value on the same fakes. `TestGadget::start_effects()`
holds the effects the start asked for.

### Driving

| Driver | What it does |
|---|---|
| `query(&gadget, query)`, `query_with_prefix(&gadget, prefix, query)` | Calls `query` and returns its response and `Cmd`. Fails the test when the host would refuse the rows or the inline view, naming the rule, and when the gadget answers with an inline view the manifest does not grant (`inline-view = true` under `[permissions]`), which the host drops. |
| `update(&mut gadget, event)` | Delivers an event and returns the `Cmd` the host would act on, with the effects of the tasks it started that finished without waiting on the host. |
| `stats(&gadget, item)` | Calls `stats`. |
| `catalog(&gadget)` | Returns the list `catalog` declares. Fails the test when it differs from the list the SDK published last ("the catalog changed since it was last published"), when the host would refuse the published tree, or when an action's message does not survive its JSON. |
| `published(&gadget)` | How many times the gadget published its catalog on these fakes; `Fakes::published_catalogs()` returns the trees. |
| `subscriptions(&gadget)` | The gadget's subscriptions now. |
| `tick(&mut gadget, key)` | Fires the timer `key`. |
| `with_gadget(&mut gadget, \|g\| ..)` | Reads or changes the gadget's value. |
| `pending()` | The requests the gadget waits on, oldest first, each with its kind and target (URL, binary, domain, or the time of a sleep). |
| `answer_http`, `answer_command`, `answer_metadata`, `answer_pick` | Answer a pending request, picked by its position among those of its kind or by its target, and run what that wakes. `http_ok(body)` builds a `200` response. `answer_pick(gadget, pick, Ok(Some(ChosenFile::new(name, bytes))))` plays the user in the file panel, `Ok(None)` is a cancel. The fake checks the extension as the host does, holds the one open panel (`Fakes::close_pick_panel` closes a panel the gadget gave up on) and refuses a pick without `pick = true`. |
| `elapse(&mut gadget, duration)` | Moves the test's clock from sleep to sleep, so a chain of sleeps that fits ends within one call. |

A driver returns no tasks: a test sees them through `pending()` and
through the effects their messages ask for. `answer_*` treats the task's
message as one the host tied to a recent user action, so it may
`dismiss` or `show_message`; `elapse` and `tick` do not, so a
`dismiss` after a sleep fails the test.

The drivers fail the test, as the host would fail the call, when:

- the gadget asks for an effect the host drops at that entry point;
- a message does not encode to JSON and decode again to the same value;
- an action or a settings action returns `show_message` beside another
  effect;
- the gadget keeps asking to be called again: after 100 calls in a row
  the driver fails with "the gadget keeps waking itself".

`testing::validate(&response)` returns the rows and the inline view of a
query answer as the host takes them, or the host's refusal with the rule
it broke. `testing::dump(&inline)` writes
an inline view as the indented JSON the host receives, for snapshot
tests, and `testing::texts(&tree)` lists every text and markdown source
of a tree in tree order.

### Views

`testing::open::<V>(&gadget, OpenRequest::new(query))` opens a session of
the view `V` on a started gadget and returns a `TestSession<V>`, or the
text the view's `open` refused with. It fails the test when `V` is not
in the gadget's `define_gadget!` list. Each call of the session checks
what the host checks: the tree passes the host's check of a view with
the host's caps, and every effect is one the host honours for the call
that caused it.

| Method | What it does |
|---|---|
| `query(text)` | Types `text` after the view's prefix. |
| `run_slot(key, slot)` | Runs the action in `slot` of the actionable keyed `key`. Two actionables under one key fail the test. A disabled actionable runs nothing, as on the host. |
| `send(message)` | Delivers `message` as an action the user ran, for one the tree does not carry. |
| `select(key)` | The selection came to rest on `key` (or on nothing), in the first stop of the last tree that holds it, or without one in the stop that takes the search field's keys. Later calls carry it as the host's selection of that stop. |
| `select_in(stop_key_path, key)` | The selection came to rest on `key` in the stop at `stop_key_path`. |
| `scroll_to(key_path, start, count)` | Asks the list or grid at `key_path` for `count` items from `start`, as the launcher does when the user scrolls near the edge of what it holds. |
| `tick(key)`, `notify(&message)`, `setting(key, value)` | Fire a timer, deliver a `notify`, change a setting. |
| `pending()` | The requests the view's tasks started that nothing answered or cancelled, oldest first. `testing::pending()` lists only the gadget scope's. |
| `answer_http(pick, outcome)`, `answer_command`, `answer_metadata`, `answer_pick` | Answer a pending request of the session and run what that wakes. The answer is judged as the answer to a request a user event started when one did, and as a call without a stamp when a timer or a notify did. |
| `elapse(duration)` | Moves the test's clock from sleep to sleep, finishing those of the session and of the gadget scope in time order, judged without a stamp: a `dismiss` after a sleep fails the test. |
| `run_woken()` | The call the host makes for a session whose tasks another owner woke, with no events. Does nothing when none is ready. |
| `close()` | Ends the session. |

Each call returns the `Cmd` the view answered. The readers are `tree()`
(the last tree as the host took it), `collection(key_path)` (the list or
grid there: its total and the excerpt it carries), `item_keys()` and
`item_titles()` (the actionables in the rows and cells of the lists and
grids, with their labels), `stop_keys()` (the keys the selection steps
through, in tree order: no disabled actionable but a disabled row or
cell), `texts()`, `images()` (the keys and byte counts the last
call sent), `outline()` (the actionables as a screen reader meets them),
`subscriptions()` and `open_effects()`. `Fakes::current().notified()`
lists the `notify` calls the gadget made, with the session each named.

### The fakes

`Fakes::current()` reads what the gadget did and sets what the host
answers: the clipboard (`clipboard_text`, `clipboard_writes`,
`fail_clipboard`), the opener (`opened`, `fail_opener`), settings
(`set_setting`), frecency (`set_frecency`), files and assets (`put_file`,
`put_asset`, `assets_read`), the platform, the local time and path
variables (`set_platform`, `set_local_now`, whose default is the Unix
epoch in UTC, `set_path_variable`), HTTP (`http_requests`,
`http_urls`), website metadata (`set_website`), requests
(`started_requests`, `cancelled_requests`, `refuse_next_start` to make
the next start of a kind fail with a `StartError`, and `finish_http`,
`finish_command`, `finish_metadata` and `finish_sleep` to end one by its
id), logging (`set_log_level`, `take_logs`) and views (`notified`). SQL runs
on the in-memory database, so a test reads and writes it through
`sql_storage::connection()`; `fail_connection` and `fail_next_sql` make
the connection or the next statement fail with a `SqlError`. The state of the fakes
belongs to the test's thread; `testing::start` and `testing::fakes()`
begin a fresh one.

---

## Limits

The host bounds what a gadget may use (ADR 0045, ADR 0044). A call that
runs past a bound stops, and the gadget is turned off like one that
[crashed](#crashes). The cause says which bound it hit: "ran longer than
its time limit of 60 s" or "grew past its memory limit of 256 MiB".

- **Time.** `query.answer` and every call of the `ui` export,
  `ui.describe` included, get 60 seconds; `enable`, `query.describe`,
  `update` and `stats` get 120 seconds, and so does instantiating the
  component. Actions, settings actions, shortcuts, setting changes,
  timer ticks and finished requests run in `update`, so each of them
  gets 120 seconds. `stop`, and a view's `close` when the gadget is
  turned off, get 10 seconds, the same time the app gives every gadget
  when it quits.
- **Slow calls.** A call of the 60-second class (`query.answer` and the
  `ui` export) that has run for 2 seconds, and a call of the 120-second
  class that has run for 10 seconds, is reported on the
  gadget's card in Settings and in its console: a note naming the call
  and its limit, which goes when the call ends, with one record saying
  after how long. The call goes on; only its limit stops it. The
  time counts from when the call starts to run, a SQL statement or a
  wait included.
- **Time in the host.** The limit is wall time from the start of the
  call. A WASI wait (such as `std::thread::sleep`), a wait for the
  opener, a SQL statement and copying a large argument all count, so a
  call that sleeps its limit is stopped. A request a task starts runs
  outside the call and costs it nothing.
- **Memory.** All memories and tables of a gadget together are limited
  to 256 MiB. A component may declare at most 128 instances, 16
  memories and 16 tables.
- **Data handed over.** What a gadget hands the host in one call, or
  returns as one result, is limited to 48 MiB.
- **A busy gadget.** While one of the gadget's calls (an `update`, a
  `stats` call, a view call or a query) has run for more than 500 ms,
  and while the gadget starts, queries skip the gadget. When that call
  or the start ends, the host searches the gadget again for the query on
  screen, as a `rerun_query` asks. Its catalog still matches: the host
  keeps the published list and needs no call for it.
- **Views.** A gadget has at most 8 sessions open at once. One tree holds
  at most 2 000 nodes and 512 KiB of text, 24 levels, 256 children per
  container and 4 KiB per action command; a key is 1 to 128 bytes and a
  line of text 256 graphemes. A list or grid goes as an
  excerpt of at most 512 items (`MAX_EXCERPT_ITEMS`, `MAX_LIST_ITEMS`) within
  1 000 nodes (`MAX_EXCERPT_NODES`). A collection has at most 4 096
  sections, and the host refuses a tree with more. A block of text (a `text`,
  a `markdown` source) holds at most 128 000 characters, and one tree
  opens at most 200 markdown links. An inline view is at most 140 points
  tall, and its card cuts the end of what does not fit.
- **Images.** One image is at most 8 MiB, and the host keeps at most
  32 MiB of image bytes for a session. A tree names at most 256 image
  sources. A raster picture is decoded only up to 4 096 pixels a side
  and 64 MiB; a gadget's decoded pictures take at most 64 MiB and its
  decodes at most 32 million pixels a second. A gadget has two decodes in
  flight and a website one, and a decode counts as hung after 15
  seconds (see [When pictures do not show](#when-pictures-do-not-show)).

The limits of SQL, files, HTTP and commands are under each service in
[Host APIs](#host-apis-wit-imports).

---

## Manifest (`manifest.toml`)

The full schema is in the crate `torchsnap-gadget-manifest`
(`gadgets/gadget-manifest/src/`: `lib.rs`, `api.rs`, `settings_page.rs`,
`page.rs`, `permissions/*.rs`, `storage.rs`, `paths.rs`).
Every table is documented inline there. The host and the SDK's
`testing` harness parse a manifest with the same code, so a gadget's
tests refuse what Torchsnap refuses (see [Starting](#starting)). The
rules for the prefixes a gadget names in code are the host's
(`crates/torchsnap-gadget-runtime/src/manifest/prefix_rules.rs`).

A key at the top of the manifest or in its `[gadget]` table that
Torchsnap does not read, such as a misspelt `prefixs` or a `[permission]`
table, does not stop the gadget from loading. Torchsnap writes a warning
to the gadget's console for each one: "manifest.toml has the key
`gadget.prefixs`, which this Torchsnap does not know and ignores". Keys
inside the other tables are not checked this way; `[permissions]` and
`[settings-page]` refuse an unknown key.

### `[gadget]` (required)

```toml
[gadget]
id          = "mygadget"            # lowercase a-z 0-9 hyphens; no leading/trailing -
name        = "My Gadget"
description = "Short one-liner"
version     = "0.1.0"               # a semantic version
wasm        = "mygadget_gadget.wasm" # gadget-relative path to the component
icon        = "heroicons:bolt"       # or "emoji:🧮", a data URL, or a gadget-relative path to a WebP image
api         = "0.16"                 # required; written by `cargo torchsnap build`
platforms   = ["macos"]              # optional: the systems the gadget runs on
```

There is no `prefixes` key: a manifest that has one does not load, and
the search prefixes live in `Gadget::PREFIXES` (see
[Prefix routing](#prefix-routing-adr-0008-adr-0044)).

`api` is the gadget API the component was built for: `major.minor` of
the WIT packages. The host compares it with its own
when the gadget is enabled and when an install is reviewed. A gadget
built for another API does not start. Settings show the gadget as failed
to start with "<Gadget> was made for an older version of Torchsnap.
Install an updated version of the gadget.", and the install review
refuses it with the same sentence. A gadget built for a newer API than
the host's reads "<Gadget> needs a newer version of Torchsnap. Update
Torchsnap." The log gets a warn record for the gadget's developer with
the versions: "built for gadget API 0.15, this Torchsnap needs 0.16,
rebuild the gadget against the current SDK". A manifest without `api`
does not load and says so (ADR 0026). A component that declares the
host's `api` but imports another version of an interface fails to link
with wasmtime's message, which names the import.
`cargo torchsnap build` (which `just build-gadget` runs) writes the
value of the WIT packages into `manifest.toml`, and
`cargo torchsnap bundle` does so before it packs the archive. A value that is not
`major.minor` fails the manifest load.
The host checks `api` before it parses the settings page and before it
refuses a `prefixes` key, so a gadget for another API gets the version
message and not a page or prefix error.

`platforms` names the systems the gadget runs on: a list of `"macos"` and
`"linux"`. Without the key the gadget runs on every system. An empty list
or another value fails the manifest load. On a system the list leaves
out, the host does not load the gadget: Settings do not list it, and its
console holds one Info record saying so. The install review refuses it
with "This gadget runs on macOS only.". The gadget's id and display name
stay reserved all the same.

An `icon` is one of four forms: `heroicons:<name>`, `emoji:<character>`
(the character is drawn as text), a `data:image/<type>` URL, or a path to an image file. It shows in the settings sidebar and on
the Gadgets page. A data URL carries the image itself, base64 or percent
encoded, and a URL longer than the base64 form of a 1 MiB file keeps the
default icon. The path is relative to the gadget root and names a file
inside the gadget archive. The app decodes PNG, WebP, ICO, JPEG, GIF (first frame) and SVG, and
WebP is the format the manifest names. It scales the picture to a
square, so a picture that is not square is stretched. A file larger than 1 MiB, a
picture with a side longer than 1024 pixels, a missing file and a file
that is none of these formats keep the default icon. An SVG is rebuilt from a subset first, listed under [Icons](#icons). The image is
read and decoded off the main thread, and the default icon shows until it
is ready.

`id` validation is enforced by `validate_gadget_id` in
`gadgets/gadget-manifest/src/lib.rs`; the same string becomes the
SQL namespace, settings prefix, frecency scope, data directory
name. An id is lowercase letters, digits and hyphens, with no hyphen at
either end; two hyphens in a row are allowed. A refused id names the id
to use: "gadget id `app.calc` contains invalid character `.`: only
lowercase letters, digits and hyphens are allowed, use `app-calc`".
Write a reverse-domain id with hyphens, such as
`app-torchsnap-calculator`.

`version` is a semantic version such as `1.2.0` or `1.0.0-beta.1`. A
manifest with another value, such as `latest` or `1.0`, fails to load
with "invalid `gadget.version`: `latest` is not a semantic version such
as `1.2.0`", checked for every gadget API.

### `[settings]`

Default values applied to the settings store on first load.
Existing user values are never overwritten. Values are arbitrary
JSON-compatible scalars / structures.

```toml
[settings]
heuristic_enabled = true
retention_days    = 30
```

### `[storage.sql]`

Per-gadget SQLite database. The host creates the database file
and applies migrations *before* the gadget's `start` runs. The table
grants the database by itself: there is no permission for it.

```toml
[storage.sql]
migrations = [
    "migrations/001_init.sql",
    "migrations/002_add_index.sql",
]
```

Each path is gadget-relative. The files are plain SQL, so a unit test
can share them through `include_str!`.

`max-size` names the size the database may grow to, a whole number with
`KiB`, `MiB` or `GiB` (`max-size = "512 MiB"`), and so do its temporary
tables. Without it the bound is 256 MiB. A value below 1 MiB, a TOML
number or another form refuses the manifest; a value past 4 GiB is held
to 4 GiB with a warning in the gadget's console (and in `testing::start`'s
output). The install review names a bound other than 256 MiB, and an
update that raises it asks the user again. A write past the bound fails
with "database or disk is full". An update that lowers the bound below
the database's size keeps the data: the gadget starts and reads, writes
that need room fail, and the console says so until the gadget deletes
rows and calls `db.vacuum()`.

```toml
[storage.sql]
migrations = ["migrations/001_init.sql"]
max-size = "1 GiB"
```
Migrations follow the same rules as the gadget's other SQL (see
"What gadget SQL can reach" under `sql_storage`); a migration
that the host refuses fails the gadget's enable.

The host runs the migrations the database has not run yet in one
transaction and counts the ones that ran in `user_version`. A
migration that fails rolls back every migration of that start, and the
next start runs them again. A migration cannot begin, commit, end or
roll back a transaction itself: `BEGIN`, `COMMIT`, `END` and `ROLLBACK`
fail with "not authorized". `SAVEPOINT`, `RELEASE` and `ROLLBACK TO`
work. A database whose `user_version` is larger than the number of
listed migrations does not open, so a gadget's own statements should
leave `user_version` alone. A migration file that holds a NUL byte is
refused before any migration runs, since SQLite would end the text
there; so is a statement of a call. The SDK's `testing` fake runs the
migrations the same way.

### `[settings-page]`

The settings page, described in [Settings page](#settings-page).

### `[frontend]` (ignored)

`[frontend]`, `[frontend.views]`, `[frontend.inline-views]` and
`[frontend.settings]` have no effect: the host reads none of the files
they name and checks none of their paths (ADR 0035), and warns about the
`frontend` key in the gadget's console. Delete them.

### `[permissions]`

Capability opt-ins. **Deny by default**: a permission that is omitted
means the gadget has no access to that service. The host checks every
import of the component before it starts: a component that imports a
service its manifest does not grant does not start, with the error
"gadget `<id>` imports interfaces without matching permissions: [...]".
A key that `[permissions]`, one of its tables or a
`[[permissions.command]]` rule does not know, such as a misspelt
`clipboad` or `sql-storage`, which is not a permission, refuses the
manifest with an error naming the key. Grant the permissions of the
services the gadget's code calls:

| Service | Permission |
|---|---|
| `clipboard` | `clipboard = true` |
| `sql-storage` | `[storage.sql]`, which is not a permission |
| `path-resolver` | `path-resolver = true` |
| `website-metadata` | `website-metadata = true` |
| `opener` | `[permissions.opener]` |
| `filesystem` | `[permissions.filesystem]` with `read` patterns, `pick = true`, or both |
| HTTP requests | `[permissions.http]` |
| Command requests | `[[permissions.command]]` |
| `AppIcon` icons | `app-icons = true` |
| An [inline view](#inline-view) | `inline-view = true` |

`logging`, `platform`, `assets`, `requests`, `settings`, `frecency` and
the gadget package's `catalog` and `ui-host` need no permission.

A grant can be refused in four ways:

- The component imports an interface that needs a grant it lacks: the
  gadget does not start, with the message above.
- The manifest breaks a rule, such as an unknown permission key, a
  command rule that overlaps another or a path that leaves the gadget:
  the manifest does not load.
- A call asks for more than the grant allows, such as a scheme or a path
  the opener's grant leaves out: the call fails with the service's
  `Denied`, and a request the host refuses to start is a
  `RequestError::Rejected` holding `StartError::Denied` (see
  [Work that takes time](#work-that-takes-time)).
- The gadget is built for another gadget API: it does not start, with the
  message of [`[gadget]`](#gadget-required).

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
pick = true                          # for filesystem::pick_file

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
`gadgets/gadget-manifest/src/permissions/command.rs` and ADR 0021.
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

A table of shortcut ids to `{ label, default }`; an id uses lowercase
letters, digits and hyphens between them. The combo lives under
the settings key `shortcut.<id>`, which a `shortcut` item of the
settings page edits. When the user presses the combo, `update` gets
`GadgetEvent::Shortcut(id)`. No launcher is open then: `open_settings`
opens the gadget's section in Settings, and the other effects follow the
[table](#effects). A call that fails is logged as an error record
(`gadget.shortcut`).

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

A manifest that declares `[shortcuts]` or a settings
page with a `stats` or `action` item needs the `gadget-events` export;
without it the gadget does not start. `query` is optional: a component
without it claims no prefix. A gadget written with the SDK has every
export.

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

The `world gadget` block in `torchsnap-gadget.wit` imports fourteen
interfaces of `torchsnap:host`: `logging`, `clipboard`,
`sql-storage`, `frecency`, `settings`, `opener`, `requests`, `http`,
`filesystem`, `assets`, `command`, `platform`, `path-resolver` and
`website-metadata`, and four interfaces of `torchsnap:gadget`: the
type-only `tree` and `ui-types`, `catalog`, whose `publish` the SDK calls
for [catalog entries](#catalog-entries), and `ui-host`, whose `notify` is
the SDK's `notify`. The interfaces that start work
on a capability (`http`, `command` and `website-metadata`) have their own
records, a `start` and a `take`; `requests` holds `start-sleep`, `cancel`
and the types they share (ADR 0044).

The prelude brings the SDK's modules into scope, one for each host
service with the types it shows: `assets`, `clipboard`, `command`,
`filesystem`, `frecency`, `http`, `logging`, `opener`, `path_resolver`,
`platform`, `settings`, `sql_storage`, `time` and `website_metadata`,
and `cache`, a rate-limit cache (`RateLimitCache`) that holds the value
of an expensive fetch for a time to live, one second by default, since
the last successful fetch. The generated bindings behind the modules are
hidden: no public item of the SDK names a generated type. The error
types and the records of responses and results can grow, so a `match` on
an error ends in a `_` arm.

### `logging`

The host takes records by level: every level while the user has the
developer console on, and in a release build the levels of its log file:
warn and error unless the user chose a more verbose level. The file line of a record carries its message, its `key = value`
pairs and its duration as written, and users attach that file to bug
reports: keep secrets and text the user typed out of warn and error
records. `logging::enabled(level)` says whether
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
the gadget, so the console can show everything one call wrote. There
are no spans and no handles to carry around.

### `clipboard`

Needs `[permissions] clipboard = true`. Single operation:
`clipboard::write_text(text) -> Result<(), ClipboardError>`.
`ClipboardError::Denied(String)` is reserved for a rule that
forbids a write outside the window after a key press, which this host
does not apply yet, and `ClipboardError::Other(String)` is the failure of
the host's clipboard backend. Read access is intentionally
not exposed: sandboxed gadgets must not be able to slurp arbitrary
host clipboard contents (see the doc comment on `interface
clipboard` in `deps/host/host.wit`).

### `sql_storage` (WIT `sql-storage`): per-gadget SQLite

Available only when the manifest declares `[storage.sql]`.
`sql_storage::connection()` returns a handle at once. The host has
initialized the database before `enable`, so every call on the handle of
a gadget with the table reaches it; for an instance that has no open
database, every call on the handle fails with `SqlError::Other`. A failed
call is a `SqlError`: `Full(text)` (no room left, or the gadget's size
bound is reached), `TooLarge(text)`, `Busy(text)`, `Constraint(text)`,
`InvalidStatement(text)` or `Other(text)`. Every text names the call and
gives SQLite's or the host's words. The type can grow, so a `match` ends
in a `_` arm. The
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

let rows = query_all(&db, "SELECT id, expression FROM history ORDER BY id DESC LIMIT 50", &[])
    .map_err(|e| format!("select: {e}"))?;
for row in &rows {
    if let (Some(id), Some(expr)) = (row.integer(0), row.text(1)) {
        info!(id = id, expr = expr; "history row");
    }
}
```

The WIT `sql-value` variant deliberately omits the host's
internal `List` variant: gadgets build their own `IN (?, ?, ?)`
clauses (one `?` per element) before calling `query` / `execute`.
Several rows at once and transactions have calls of their own (below).

`INSERT`, `UPDATE`, `DELETE` and `REPLACE` for many rows go through
`db.execute_batch(sql, &rows)`: the host prepares the statement once and
runs it for each row in one call, which is far faster than one `execute`
per row. A statement of another kind (a `SELECT`, a `WITH`, a transaction
statement) fails with `InvalidStatement` before any row runs. With no
transaction open, the batch runs in one of its own and a failing row undoes
all of it. The error is a `BatchError { row, error }`, where `row` is the
index of the failing row in your list (`None` when the batch stopped before
its first row). A batch checks the time limit between two rows, like a
statement does. The SDK splits a batch whose rows pass 8 MiB into several
host calls, as the host stops a call whose arguments pass 48 MiB, and keeps
it atomic with a transaction of its own.

`db.begin(BeginMode::Immediate)` (or `Deferred`) returns a `Transaction`
that runs the statements of the handle (`execute`, `query`,
`execute_batch`) and ends with `commit()` or `rollback()`. Dropping it
without either rolls it back in the host at once, which is what a task that
is cancelled or replaced does too, and what `?` on an error does:

```rust
fn import(db: &SqlHandle, rows: &[Vec<SqlValue>]) -> Result<(), SqlError> {
    let tx = db.begin(BeginMode::Immediate)?;
    tx.execute_batch("INSERT INTO words (term, translation) VALUES (?, ?)", rows)
        .map_err(|failure| failure.error)?;
    tx.execute("UPDATE import SET done = done + 1", &[])?;
    tx.commit()
}
```

In a transaction, a batch that fails stops at its row and leaves the rows
before it in the transaction for you to keep or roll back. A `begin` while a
transaction is open, one begun with a `BEGIN` statement included, and a
`BEGIN`, `COMMIT`, `END`, `ROLLBACK`, `SAVEPOINT` or `RELEASE` statement
while a `Transaction` is open, fail with `InvalidStatement`. A transaction
you begin with a `BEGIN` statement is not tied to a task and stays open
until the instance ends, where the host rolls it back as before.

Some failures make SQLite roll back the whole transaction: a single-row
write past the database's size bound, an interrupt at the call's time
limit, a constraint resolved with `OR ROLLBACK`. A statement that writes
many rows into a table with a constraint keeps a journal of its own and
fails alone, and the transaction goes on. After a rollback by SQLite the
text of the failing statement's error says so ("the statement failed and
SQLite rolled the transaction back"), and every later call, a query
included, fails with
`InvalidStatement` ("SQLite rolled the transaction back when an earlier
statement failed: end it with ROLLBACK before running another statement")
until you end the transaction: with a `ROLLBACK` statement after a
`BEGIN`, or with `rollback()` or a drop of the `Transaction`. A `COMMIT`
or `commit()` then fails ("nothing was committed") and ends it too. So no
write lands outside the transaction, and code that passes errors on with
`?` stops at the first failure.

`db.vacuum()` asks the host to run SQLite's `VACUUM` on the gadget's
database, which rebuilds the file without the free pages deleted rows
left, so it shrinks. It runs under the call's time limit like a
statement: call it from `update` or a task, not from `query`. It fails
inside an open transaction ("cannot VACUUM from within a transaction"),
and it takes time and temporary disk space in proportion to the
database. Its last step, the copy back into the file, is one no time
limit stops; a VACUUM still in it at the time limit is given up like a
statement. A database file of 1.4 GB with half its rows deleted took 3.6
seconds to vacuum in a release build on an Apple M4 Pro, so a file at the
4 GiB bound takes about 11 seconds, an extrapolation.

`INSERT INTO <table>(<table>) VALUES('rebuild')` rebuilds the index of
an FTS5 table from its content, in time that grows with the database:
25.5 seconds at 1 GiB, about 100 to 160 seconds at the 4 GiB bound. It
runs under the call's time limit like any other statement, as do the FTS5
commands `'optimize'` and `'integrity-check'`. A rebuild that outlasts the
limit fails like any statement past it (see the bounds below). Do the
rebuild of a large index in a migration, which runs for up to 5 minutes.

An index on an internal table of a full-text table, such as
`CREATE INDEX burn ON notes_data(...)` for the FTS5 table `notes`
(`<table>_data`, `_idx`, `_docsize`, `_content`, `_config`, and for FTS4
`_content`, `_segments`, `_segdir`, `_docsize`, `_stat`), fails, in a
statement and in a migration, with "the index burn on notes_data is not
allowed: indexes on the internal tables of the full-text table notes are not
allowed". So does a statement that makes a table such an internal table with
an index or a trigger on it, such as a rename of a full-text table onto the
name of a table the gadget made before; the gadget's database is not used
again after it. A database that holds one does not open, and the gadget's
console says why.

A statement runs on the host for the gadget and counts against the
call's time limit (see [Limits](#limits)). Its bounds:

- A statement is interrupted when the time the call has left is used
  up, and fails with "the statement ran past the
  call's time limit". Time waiting for a lock counts: the wait ends at
  the time limit, when the gadget is turned off, or after 5 seconds.
  `PRAGMA busy_timeout` reads 0 on a gadget's connection.
- SQLite looks at the clock only at the end of a loop and when it returns
  a row, so a statement without a loop is not interrupted. The host runs
  the statement on a thread of the gadget's own and waits for it at most
  250 ms past the time limit or past turning the gadget off. A statement
  that runs longer is given up: the call ends with the time limit, the
  gadget is turned off, and its database does not open again until the
  given-up statement has ended. Meanwhile the gadget's card in Settings
  says that such a statement still runs, and the console of the gadget
  has a warning from when it was given up and a line from when it
  ended.
- A query whose result would take more than 16 MiB fails ("the result is
  larger than 16777216 bytes"), and a statement has at most 2 000 columns.
- A gadget can neither write nor read a single value over 16 MiB, so a
  larger value stored in another way cannot be read back.
- Everything SQLite allocates for the gadget's connection counts against
  128 MiB: the connection's cache, a statement's values and rows, sorts
  and temporary tables, each with what it takes of the heap. A statement
  that needs more fails with "needed
  more than the 128 MiB of memory its database may use", the call ends,
  and the gadget is turned off. The host's own databases are not counted.
- Migrations run under the same bounds with 5 minutes as their
  deadline. While they run past 2 seconds, the gadget's console says so
  every 30 seconds and once more when they end.
  Turning the gadget off, or quitting, while they run stops them, and
  a start turned off before its database opened opens none.
- `like` and `glob` are SQLite's own, so a pattern's prefix searches an
  index: `name LIKE 'abc%'`, which ignores case, with an index on a
  column in `COLLATE NOCASE`, and `name GLOB 'abc*'` with an index in the
  default collation, case-sensitive like the range `name >= 'abc' AND
  name < 'abd'`. `PRAGMA case_sensitive_like` is refused.
- `like`, `glob`, `instr`, `replace`, the two-argument `trim`, `ltrim`
  and `rtrim`, `unhex` and `json_patch` take time that grows with the
  product of their arguments' lengths, and no time limit stops one call
  of them. Over values of 16 MiB one call runs for minutes (`like`,
  `instr`, `replace`), hours (`unhex`, `json_patch`) or days (`trim` with
  a long set of characters). One statement fits thousands of such calls
  in its 16 384 instructions. The call ends at its time limit and the
  gadget is turned off, but its database does not open again until that
  statement has ended. Keep the arguments of these functions short, or
  bound them with `substr`.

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
  the same way and fails too ("authorization denied"). SQLite reuses
  the pages that deleted rows free for later writes; to shrink the
  file, ask the host for a VACUUM with `db.vacuum()` (below).
- `PRAGMA temp_store_directory`, `data_store_directory`,
  `soft_heap_limit` and `hard_heap_limit` fail with
  `not authorized`, reading as well as setting. They change
  SQLite settings that every database connection in the app
  shares.
- SQLite's defensive mode is on. Writes to `sqlite_schema` (even
  with `PRAGMA writable_schema = ON`) and to the internal tables
  of FTS and R*Tree indexes (`<name>_segdir`, `<name>_data` and
  the like) fail with `may not be modified`; write to the index
  table itself instead.
- Of the pragmas, a gadget may set `user_version`, `application_id`,
  `foreign_keys`, `defer_foreign_keys`, `query_only` and
  `recursive_triggers`; set
  `journal_mode` to `wal`, the mode the host uses; run `quick_check` and
  `integrity_check` over the whole database or one table, which take
  time in proportion to the database and stop at the call's time limit;
  read the schema
  (`table_info`, `table_xinfo`, `table_list`, `index_list`, `index_info`,
  `index_xinfo`, `foreign_key_list`, `foreign_key_check`); and read the
  settings the host chose (`journal_mode`, `synchronous`, `busy_timeout`,
  `cache_size`, `temp_store`, `page_size`, `page_count`, `freelist_count`,
  `auto_vacuum`, `encoding`, `schema_version`, `data_version`,
  `collation_list`). Every other pragma fails with
  `not authorized`, reading as well as setting: some change how much
  memory or time the connection takes (`temp_store`, `cache_size`,
  `mmap_size`, `threads`).
- Of SQLite's functions a gadget may call the core, aggregate, window,
  date and time, JSON and full-text search functions, FTS3's `optimize`
  among them, and R*Tree's `rtreecheck`, which takes time in proportion
  to the index and stops at the call's time limit. `json_patch`,
  `jsonb_patch`, `json_pretty` and `unhex` take time that grows with the
  product of their arguments' sizes, and no time limit stops one call of
  them. `rtreedepth`, `rtreenode`, `fts3_tokenizer`,
  `load_extension`, `sqlite_log` and the `sqlite_compileoption_*`
  functions fail with `not authorized to use function`, and so does
  reading `dbstat` or creating a table of that module. A function a
  later SQLite adds is refused until the host lists it. Called from a
  column's default, or from a CHECK constraint, index or generated
  column of a database written before, such a function fails with
  `<name>() is not allowed in a gadget's SQL`.
- `ALTER TABLE` renames tables and columns, adds and drops columns, adds
  and drops constraints (`ADD CHECK`, `ADD CONSTRAINT`, `DROP
  CONSTRAINT`) and sets and drops NOT NULL (`ALTER COLUMN ... SET NOT
  NULL`, `... DROP NOT NULL`). Adding a constraint or setting NOT NULL
  fails with "constraint failed" when an existing row breaks it. A column
  added with a CHECK constraint, a generated column added NOT NULL and a
  column added to a STRICT table work too: SQLite checks the existing
  rows with `quick_check` over the table.
- A statement or migration file that names one of SQLite's internal
  functions for `ALTER TABLE` (`sqlite_rename_column`,
  `sqlite_rename_table`, `sqlite_rename_test`, `sqlite_rename_quotefix`,
  `sqlite_drop_column`, `sqlite_drop_constraint`, `sqlite_fail`,
  `sqlite_add_constraint`, `sqlite_find_constraint`) fails with "a
  gadget's SQL may not name SQLite's internal function <name>", in any
  case, quoted or not, and also in a string or a comment. A CHECK that
  `ALTER TABLE` adds would run them with the gadget's arguments. A
  longer name such as `sqlite_failure_count` is fine. A database whose
  schema names one, written by an earlier Torchsnap, does not open: the
  gadget does not start, and its card and console name the function.
- Triggers, foreign key actions included, may fire each other at most 16
  levels deep; past that the statement fails with "too many levels of
  trigger recursion". With `PRAGMA recursive_triggers = ON` a trigger
  fires itself, within the same 16 levels.
- A function takes at most 127 arguments. A statement may be at most
  1 MiB of SQL and compile to at most 16 384 instructions; past that it
  fails with "the statement compiles to more than 16 384 instructions or
  needs more memory than SQLite could get". A statement of a migration
  may compile to at most 32 768 instructions, which a seed of about
  16 000 rows in one `INSERT ... VALUES` reaches; past that the start
  fails with "the migration statement compiles to more than 32 768
  instructions or needs more memory than SQLite could get". A migration
  file has no SQL length limit of its own beyond the 32 MiB the host
  reads of a file.

The host's own stores (frecency, website metadata cache,
clipboard history) open their databases through the same
storage layer and follow the same rules.

### `frecency`

Needs no permission. Read-only. The host records a selection before the
action reaches the gadget and applies score bonuses to the rows of the
result list; neither requires gadget code. The interface exposes only:

```rust
frecency::is_enabled() -> bool
frecency::top_items(view: Option<&str>, limit: u32) -> Vec<FrecencyItem>
```

`top_items` returns the items with the highest scores first, each with
the `key` the gadget's tree gave it and a `score` that is a relative
ordering key and no magnitude; items with a score of zero are left out,
and the list is empty when frecency is off or no history exists. `None`
reads the rows of the result list, `Some(name)` the items of the view of
the gadget with that name, matched byte for byte. A key that starts with
`view:<name>:` belongs to the view `name`, so the prefix `view:` is
reserved: the host does not record a result row whose key starts with it.

Use `top_items` to drive empty-query "most-used first" ordering
in an empty-query browse mode (e.g. the emoji picker's). There is
**no `record` operation** in the WIT, so gadgets cannot push
synthetic frecency events. A view that sets `RECORD_FRECENCY` has its
items recorded by the host, and the view reads them with
`top_items(Some(name), limit)` (see
[Ranking and frecency in a view](#ranking-and-frecency-in-a-view)).

### `settings`

Needs no permission. Gadget-namespaced reads only.
The raw WIT (`settings::get(key) -> Option<String>`) returns
JSON-encoded values; the SDK's `gadgets/gadget-sdk/src/settings.rs`
wraps it:

```rust
let verbose: bool = settings::get_or("verbose", false);
let greeting: String = settings::get_or_else("greeting", || "(unset)".into());
```

Writes from the gadget side are not exposed: the settings window is
the single source of change. The gadget reacts to changes through
`GadgetEvent::SettingChanged` (see [Setting changes](#setting-changes)).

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
including a relative path and a URL, fails with `InvalidPath` and nothing
is opened. Use `open_url` for URLs.

Errors come back as `OpenerError`: `Denied(String)` for a
scheme, an `open-path` or a `reveal-path` the grant leaves out,
`InvalidUrl(String)`, `InvalidPath(String)` and `Other(String)`, the
failure of the host's opener backend. The type can grow, so a `match`
ends in a `_` arm.

### `http`

HTTP requests run in a [task](#work-that-takes-time). Declare the
allowed origins:

```toml
[permissions.http]
origins = ["https://api.duckduckgo.com"]    # or ["*"] for trust-all
```

```rust
use std::time::Duration;
use torchsnap_gadget_sdk::http::{self, Request};

async fn instant_answer() -> Result<Vec<u8>, String> {
    let response = http::fetch(
        Request::get("https://api.duckduckgo.com/?q=rust&format=json")
            .timeout(Duration::from_secs(5)),
    )
    .await
    .map_err(|e| format!("fetch: {e}"))?;
    Ok(response.body)
}
```

A gadget starts it with `Cmd::task` or `Cmd::run`. A gadget that
imports `http` without `[permissions.http]` does not start, and a
request for an origin outside the list is refused when it starts
(`RequestError::Rejected` holding `StartError::Denied`).

Origins are normalized (`url::Origin::ascii_serialization`) at
manifest parse time, so spelling variants (`https://x/`,
`HTTPS://X`, `https://x:443`) all collapse to the same canonical
form. HTTP status codes (`4xx`, `5xx`) are **not errors**:
`HttpError` covers only the failures where no response came:
`Denied` (a redirect hop or a DNS answer left the allowed
origins or reached a private address), `ConnectionRefused`, `TimedOut`,
`DnsFailed`, `TlsFailed` and `Other`, which arrive as
`RequestError::Failed`. A URL or a method that does not parse is refused
when the request starts, as `StartError::InvalidArgument`.

Only `http` and `https` URLs with a host are allowed, also under `"*"`.
Torchsnap follows a redirect only to an origin the list grants; a
redirect elsewhere fails with `Denied` naming that origin.

A request never reaches a private address (loopback, `10.0.0.0/8`,
`172.16.0.0/12`, `192.168.0.0/16`, link-local with `169.254.169.254`,
the shared range `100.64.0.0/10`, their IPv6 counterparts), also under
`"*"` and also when a listed name resolves to one. The check holds for
the address Torchsnap connects to. NAT64 addresses count by the IPv4
address in them under the well-known prefix `64:ff9b::/96` and are
refused under the local-use prefix `64:ff9b:1::/48`; under a prefix a
network picks for itself, they count as public. On an IPv6 network, a
device's global address counts as public: another device on the
network, the router or a service on the Mac that listens on all
addresses stays reachable that way. VPN tools that answer names with
addresses from `198.18.0.0/15` (fake-IP mode) resolve names themselves,
so the check does not hold under them. Two ways open a private address:

- An origin that names `localhost` or the IP literal, such as
  `http://localhost:9993`, reaches exactly that address and port.
  `localhost` means `127.0.0.1` and `::1` without asking DNS. The install
  review marks such an origin as a warning, "on this Mac" for `localhost`
  and loopback addresses, "on your local network" for the others.
- `local-network` lists origins whose names may resolve to private
  addresses, for a service found by name (a NAS, a tailnet name):

  ```toml
  [permissions.http]
  origins = ["http://nas.lan:8123"]
  local-network = ["http://nas.lan:8123"]
  ```

  Each entry must also be in `origins`, and `"*"` is not allowed there.
  The install review shows each as "on your local network". The name's
  DNS decides where the request goes, so whoever controls that DNS can
  point it at any device on the network.

A redirect from a public server never leads into a private destination,
with or without these grants. A private destination in the request's own
URL is refused when it starts (`RequestError::Rejected`); one reached by
a redirect or a DNS answer fails with `Denied`. Gadget requests
ignore the proxy environment variables.

A request without `.timeout(..)` gets 10 seconds; a timeout above 5
minutes is cut to 5 minutes. A response is capped at
16 MiB; `.max_body_bytes(..)` can lower the cap, never raise it, and a
longer body is an `HttpError::Other`.

`.insecure_tls(true)` disables certificate validation, which
self-signed local daemons (Docker over TLS, k3s, zerotier-one)
need. The origin allowlist still gates which endpoint the gadget
can reach.

### `filesystem`

Read-only filesystem access through a manifest-declared
allowlist, and the file the user picks:

```toml
[permissions.filesystem]
read = [
    "${xdg-config}/myapp/config.toml",
    "/var/lib/myapp/data/*.json",
]
pick = true
```

`read` and `pick` are independent. A section needs at least one of them: a
gadget that only asks for files declares `pick = true` and no `read`.

Glob syntax: `*` matches a single path segment, `**` matches
across segments. `?`, character classes, and brace alternation
are intentionally not supported.

Five operations:

```rust
filesystem::read(path) -> Result<Vec<u8>, FsError>
filesystem::exists(path) -> bool               // false on any failure
filesystem::metadata(path) -> Result<FileMetadata, FsError>
filesystem::open_read(path) -> Result<FileReader, FsError>
filesystem::pick_file(extensions).await -> Result<Option<PickedFile>, RequestError<PickError>>
```

The host canonicalizes the requested path (resolving symlinks
to their real target) before matching against the canonicalized
manifest allowlist. A symlink that points outside the allow
set is rejected because the resolved real path no longer
matches.

`read` reads regular files of up to 16 MiB. A longer file is
`FsError::TooLarge(limit)` with the limit in bytes, and a directory, a
FIFO or a device is `FsError::NotAFile`. A file that iCloud holds and that
is not on this Mac is `FsError::NotDownloaded` in a call a view makes;
any other call waits for the download. A path whose directory was swapped
for a symlink after the path was checked fails with `FsError::Io`. The
other cases are `Denied` (the path is outside the allowlist),
`InvalidPath` (not absolute, a `..`, `.` or `//` segment, empty or a NUL
byte), `NotFound` and `Other`, and the type can grow, so a `match` ends
in a `_` arm. `metadata` returns `size_bytes`, `modified_unix_ms` (an `i64`
of Unix milliseconds) and `is_symlink`, which is read before the symlink is
resolved.

`open_read` opens a regular file for reading in parts, under the checks of
`read` (the allowlist, the canonical match, no symlink in any component),
and the length of the file is no limit. The `FileReader` has
`size_bytes()` and `modified_unix_ms()` as they were at the open and
`read_at(offset, max_bytes)`, which returns up to `max_bytes` bytes from
`offset`: fewer only at the end of the file, none at or past it. A
`max_bytes` over 16 MiB is `FsError::TooLarge(16 MiB)`. The reader holds the
file it opened, so a rename over the path does not change what it reads. A
gadget holds at most 8 readers (a ninth `open_read` is `FsError::Other`);
a reader closes when it is dropped and when the instance ends.

#### Asking the user for a file

`pick_file` opens the system's file panel and waits for the user, inside a
task (`Cmd::task`, `Cmd::run`). It needs `[permissions.filesystem]
pick = true`. It resolves to a `PickedFile { name, size, reader }`, with
`reader` a `FileReader` for exactly the file the user chose, or to `None`
when the user cancels:

```rust
use torchsnap_gadget_sdk::filesystem::{self, PickError};

Cmd::task("pick", async {
    match filesystem::pick_file(&["txt", "gz"]).await {
        Ok(Some(picked)) => Msg::Picked(picked.name, picked.reader),
        Ok(None) => Msg::Cancelled,
        Err(RequestError::Failed(PickError::WrongExtension(sentence))) => Msg::Refused(sentence),
        Err(other) => Msg::Failed(other.to_string()),
    }
})
```

- The panel lists all files, so the host checks the choice: the last
  extension of the name must be one of `extensions` (lowercase, without a
  dot, compared without regard to case), so `de-en.txt.gz` has `gz`. Another
  file is `PickError::WrongExtension` with a sentence for the user, such as
  `notes.pdf is not a .txt or .gz file`. An empty list takes any file.
- The reader reads that one file and nothing else, at any size and in
  parts, as `open_read` does, and it counts toward the gadget's 8 readers.
  The host fixes its size and modification time at the open. It closes when
  it is dropped and when the instance ends, so a gadget that has to go on
  after a restart asks again.
- The gadget's other calls (views, settings actions, searches) run while the
  panel is open, as they do during an HTTP request.
- One panel is open at a time. A second `pick_file` while a panel of the
  gadget is on screen is `RequestError::Rejected` holding
  `StartError::Busy`. That holds when the gadget dropped the request of the
  first: the host cannot close a native panel, so it stays on screen and the
  gadget is busy until the user answers or closes it, and the answer is then
  discarded.
- `PickError::Other` says that no panel could be shown or that the chosen
  file cannot be opened (it is gone, is no regular file, or the gadget holds
  8 readers). A gadget without the permission gets `StartError::Denied`.
- The panel opens when the gadget asks, so ask in answer to something the
  user did, such as a settings action.

### `assets`

Read files from inside the gadget's own `.torchsnap` archive (or
development directory). **No manifest opt-in**: every gadget
can read its own bundled files. Spatial isolation is enforced
by `validate_gadget_path`.

```rust
use torchsnap_gadget_sdk::assets::AssetsError;

match assets::read("data/seed.json") {
    Ok(bytes) => /* parse and use */,
    Err(AssetsError::NotFound) => /* optional asset, fall back */,
    Err(AssetsError::InvalidPath(msg)) => /* programmer bug */,
    Err(AssetsError::Io(msg)) => /* archive corrupted */,
    Err(other) => /* a case the SDK adds */,
}
```

A file of an installed `.torchsnap` archive that decompresses to more
than 32 MiB is refused, and so is such a file of a gadget in directory
form: `read` returns `Io` with ``gadget file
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

Run a system process, in a [task](#work-that-takes-time). Gadgets
declare repeated `[[permissions.command]]` rules; each command must
match exactly one rule. The SDK's `gadgets/gadget-sdk/src/command.rs`
provides a builder:

```rust
use std::time::Duration;
use torchsnap_gadget_sdk::command;

async fn recent_commits() -> Result<String, String> {
    let result = command::run("git")
        .arg("log")
        .arg("--oneline")
        .arg("-n").arg("10")
        .timeout(Duration::from_secs(5))
        .output()
        .await
        .map_err(|e| format!("git log: {e}"))?;
    Ok(String::from_utf8_lossy(&result.stdout).into_owned())
}
```

A command can end in three ways:

- The host refuses to start it. A binary, an argument vector, a working
  directory, an environment or a stdin that no rule accepts is
  `RequestError::Rejected(StartError::Denied(..))`. A working
  directory inside the rule's root that is no directory, and any other
  failure while the host prepares the start, is
  `RequestError::Rejected(StartError::Other(..))`.
- The command runs and fails: `CommandError::SpawnFailed` (a bare name
  that no directory of the path holds is accepted at the start and ends
  here), `TimedOut`, `OutputTooLarge` (it carries the captured stdout and
  stderr) or `Other` arrive as `RequestError::Failed`. The type can grow,
  so a `match` ends in a `_` arm.
- The command finishes: a `CommandResult` with `exit_code` (`None` for a
  signal, which `signal` names), `stdout`, `stderr` and
  `output_incomplete`. A non-zero exit code is a result and no error.

The matcher is pure and the manifest validator rejects any pair
of rules whose argv shapes could both accept the same call, so
permission decisions never silently depend on rule ordering. No
shell, no PTY, no streaming. See ADR 0021 for the trust
model.

A command's timeout is the gadget's own, 10 seconds without one, cut to
the rule's `timeout-ms-max` and to 30 minutes. Its output is capped at
4 MiB per stream, or the gadget's own cap, cut to the rule's
`max-output-bytes` and to 64 MiB. A call that sends more stdin than the
rule's `max-stdin-bytes` is refused as `StartError::Denied`.

Writing the command's stdin, waiting for it and reading its output
share the command's timeout. A process that outlives the command and
holds its output pipes does not hold the request: 600 ms after the
command exits, the request ends with the command's exit status and the
output read so far, and the host logs a warning. The result has
`output_incomplete` set to `true`. When the request ends, and when it is cancelled, the
command's process group is killed, so a background process that stays
in the group ends with it.

Where the program runs depends on the rule's `cwd`:

- With a rule `cwd`, a call without `.cwd(...)` runs in that root
  (created if missing). A call with `.cwd(path)` must pass an
  absolute path without `..` that resolves to the root or a
  directory below it; any other path is refused with
  `StartError::Denied`, and one inside the root that is no
  directory with `StartError::Other`.
- Without a rule `cwd`, `.cwd(...)` is refused with
  `StartError::Denied`, and the program runs in an empty directory
  the host creates for that one call and removes afterwards.

Nothing a gadget can write may act as configuration for the
program. Torchsnap's own directories and, for working directories
and environment values, the gadget's own package
(`${gadget-archive}`) are off limits. The own directories are:

- the data directory, `~/Library/Application Support/app.torchsnap`,
  with every gadget's `gadget-home/<id>/`, the installed packages, the
  host's stores and `settings.json`;
- the cache directory, `~/Library/Caches/app.torchsnap`;
- the log directory, `~/Library/Logs/Torchsnap`.

The checks:

- The manifest is rejected when a rule `cwd`, a `path-under` root or
  a `literal`/`enum` value uses `${gadget-data}`, or, for `cwd` and
  env values, `${gadget-archive}`, and when a root or a path in a
  fixed value contains `..`.
- The install review refuses, and loading fails for, a rule whose
  resolved roots or fixed absolute paths lie in those areas.
- A call is denied when its working directory, or a path it passes
  for a `path-under` argument or env value, lies in or contains
  those areas. `~`, `~/Library`, `~/Library/Application Support`,
  `~/Library/Caches` and `~/Library/Logs` contain an own directory, so
  they cannot be used. The error names the folder the path lies in or
  contains.

The install review says once, for the gadget's command rules, that
each program runs outside the gadget's sandbox with the user's rights,
and marks a rule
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
constraint is refused with `StartError::Denied`. A `regex`, `glob` or
`any-string` value must not contain `/`; pass a path through a
`path-under` declaration, which hands the program the canonical
path. Fixed `literal` and `enum` values may name only absolute
paths. The manifest is rejected when a key is empty or contains
`=`, and for keys that make a program load or run other code:
`PATH`, `HOME`, `TMPDIR`, the `LD_*`, `DYLD_*`,
`GIT_CONFIG_KEY_*`, `GIT_CONFIG_VALUE_*` and `npm_config_*`
families, and the interpreter, pager, editor, ssh and git hooks
listed in `REJECTED_ENV_KEYS` in
`gadgets/gadget-manifest/src/permissions/command.rs`.

`opener`-class binaries (`open`, `xdg-open`, `start`) are rejected at
manifest parse time, by base name in any directory and in any letter
case. A call whose program is a symbolic link to one of them under
another name is refused with `StartError::Denied`. A gadget that wants "open
with the registered application" uses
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
    _ => /* an operating system the SDK adds */,
}
```

`local-now` (`time::local_now()` in the SDK) is the host's clock with the
offset of the host's time zone from UTC at that instant. WASI gives a
component the UTC clock but no time zone:

```rust
let now = time::local_now();
let local_seconds = now.unix_seconds + i64::from(now.utc_offset_seconds);
```

No permission required. Every gadget can therefore learn the user's UTC
offset without a grant, and a gadget with network access could send it
out with whatever else it sends.

### `path_resolver` (WIT `path-resolver`)

Needs `[permissions] path-resolver = true`. Resolve `${...}`
substitution variables at runtime. Useful when constructing argv
strings that must satisfy a `path-under` constraint referencing
host-resolved paths:

```rust
let helper = path_resolver::resolve("${gadget-archive}/bin/helper")
    .map_err(|e| format!("resolve the helper: {e:?}"))?;
let result = command::run(helper).arg("status").output().await;
```

Recognized variables: `gadget-data`, `gadget-archive`, `home`,
`xdg-config`, `xdg-data`.

### `website-metadata`

Shared host cache for per-domain title / description /
favicon. Gate with `[permissions] website-metadata = true`.
The SDK's `gadgets/gadget-sdk/src/website_metadata.rs` answers with a
`Metadata` enum: `Found(CacheEntry)`, `NoData`, `Unreachable` or
`Pending`. A `CacheEntry` carries `title`, `description` and `favicon`,
an `Option<String>` reference to use as an `AssetIcon` (`None` for a
site without a favicon). The types can grow, so a `match` ends in a `_`
arm.

- `website_metadata::lookup_cached(domain)` reads the cache and never
  waits. A cold cache answers `Pending` and starts no fetch. An invalid
  domain is logged and folded into `Unreachable`. Use it on
  per-keystroke paths such as `query`.
- `website_metadata::favicon_or(domain, fallback)` reads the cached
  favicon, or returns `fallback` for any other outcome:

  ```rust
  let icon = website_metadata::favicon_or(
      "example.com",
      Icon::HeroIcon("globe-alt".into()),
  );
  ```

- `website_metadata::lookup(domain)` answers from the cache when it
  can and fetches the site otherwise, inside a task. It never answers
  `Pending`. An invalid domain is `StartError::InvalidArgument`, an
  error the caller sees as `RequestError::Rejected`. open-url looks a typed domain up this way and shows its row
  once the answer arrives.

Decoding the favicon waits at most ten seconds; a favicon that could
not be decoded in time is left out of the result and is fetched again
by a later lookup, at the earliest a minute later.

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

Uninstalling a user gadget removes `gadgets/<id>.torchsnap` at once
and leaves a marker. The gadget keeps running until the next start.
The next start deletes `gadget-home/<id>/`, the gadget's compiled code
(`<app_cache_dir>/compile-cache/<id>/`) and its settings before any
gadget loads.
See ADR 0018 (distribution), ADR 0018 (install review) and ADR 0010
(SQL storage).

---

## Discovery, bundling, and distribution

### Discovery roots (ADR 0018)

The host scans three roots at startup, in precedence order:

1. **System**: `<resource_dir>/gadgets/`. Shipped inside the
   app bundle; populated at build time from
   `gadgets/bundled.toml`.
2. **Dev**: the `gadgets/` directory of the checkout. Debug
   builds only; release builds never touch this root.
3. **User**: `<app_data_dir>/gadgets/`. Where user-installed
   `.torchsnap` archives land.

A gadget id can only be registered once; the first root to
claim a given id wins, also when its copy fails to load. The ids
of `gadgets/bundled.toml` are reserved: a gadget in the User root
with one of them does not load, and an install of it is refused,
whether or not the bundled gadget loaded. The display name of a bundled
gadget is reserved too: a gadget of another source with a name that looks
like it does not load, also when the bundled gadget failed to load.
Inside a single root, an archive
(`foo.torchsnap`) wins over a sibling directory (`foo/`), except in the
Dev root, where the directory wins.

The host tags each loaded gadget with a `GadgetSourceKind`
(`system`, `dev`, `user`, `builtin`); only `user` gadgets can
be uninstalled.

### Shipping with the app

The release bundle includes only gadgets listed in
`gadgets/bundled.toml`. To add one:

1. Add the gadget id (a directory name under `gadgets/`) to the
   `gadgets` list.
2. If the gadget has search prefixes or views with prefixes, add them
   to the `[prefixes]` table under its id, such as `calculator = ["="]`
   for the prefix of its calculator view. The
   gadget's own tests fail when the two differ, and so does core's
   `bundled_gadget_wasm` test, which compares the table with what each
   built bundled gadget describes.
3. Run `just bundle`.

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
confirms. The gadget loads after a restart (ADR 0018).

To ship an update, keep the `id`, raise the `version` (compared
as semver to label an update or an older version) and only append
SQL migrations. An archive with fewer migrations than the
installed version is refused. The review marks permissions the
installed version did not have as new.

In a debug build a gadget under `gadgets/` whose id no bundled gadget
has loads as a Dev gadget. Installing an archive with the id of a
built-in, bundled or Dev gadget is refused. Try the install flow in a
release build.

### Trust model (ADR 0019)

There is no archive signing today. The sandbox is the WIT
capability surface: no ambient network access, read-only
filesystem through a manifest allowlist, write-only clipboard,
no thread spawning, no arbitrary process exec (only
manifest-declared rules). Users trust the source they got the
archive from; the host limits what the gadget can reach beyond
that. ADR 0019 documents the rationale and the triggers for
revisiting.

---

## Worked example: the Calculator gadget

`gadgets/app-torchsnap-calculator/` uses most of the gadget authoring API in one
place: an inline view answering a query, two views (one behind the prefix
`=`), SQL persistence, a retention timer, a settings page with
statistics and an action, and settings that change at run time.

### Manifest

```toml
# gadgets/app-torchsnap-calculator/manifest.toml (comments left out)
[gadget]
id = "app-torchsnap-calculator"
name = "Calculator"
description = "Evaluate math expressions with history tracking"
version = "0.1.0"
wasm = "calculator_gadget.wasm"
icon = "heroicons:calculator"
api = "0.16"

[permissions]
clipboard = true
inline-view = true

[settings]
heuristic_enabled = true
history_enabled = true
retention_days = 30

[storage.sql]
migrations = [
    "migrations/001_init.sql",
]

[[settings-page.section]]
[[settings-page.section.item]]
type = "toggle"
key = "heuristic_enabled"
label = "Detect math expressions without prefix"

[[settings-page.section]]
[[settings-page.section.item]]
type = "toggle"
key = "history_enabled"
label = "Save calculation history"

[[settings-page.section]]
title = "Retention"
[[settings-page.section.item]]
type = "slider"
key = "retention_days"
label = "Keep entries for"
min = 1
max = 365
step = 1
format = { unit = "day", plural = "days", labels = { "365" = "1 year" } }
enabled-when = { key = "history_enabled", is = true }

[[settings-page.section]]
title = "Statistics"
[[settings-page.section.item]]
type = "stats"
id = "stats"
refresh = true

[[settings-page.section]]
[[settings-page.section.item]]
type = "action"
label = "Clear history"
description = "Permanently delete all calculation history"
id = "clear-history"
button = "Clear"
style = "destructive"
confirm = "Delete all calculation history?"
```

The gadget has no `Gadget::PREFIXES`: `=` is the prefix of its calculator
view, so `query` only ever sees queries without a prefix.

### Gadget code (highlights)

The gadget's value holds the three settings it reads on every call.
`start` seeds them from the settings store, and `GadgetEvent::SettingChanged`
keeps them current:

```rust
// gadgets/app-torchsnap-calculator/src/lib.rs (excerpt)

struct CalculatorPlugin {
    heuristic_enabled: bool,
    history_enabled: bool,
    retention_days: u32,
}

define_gadget!(CalculatorPlugin, views: [CalcView, EntryView]);

impl Gadget for CalculatorPlugin {
    type Msg = Command;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
        // Seed the value from the settings store (or from the
        // manifest defaults if the store has no user values yet).
        // `GadgetEvent::SettingChanged` refreshes the fields when the user
        // toggles a control in the settings panel.
        let calculator = CalculatorPlugin {
            heuristic_enabled: settings::get_or("heuristic_enabled", true),
            history_enabled: settings::get_or("history_enabled", true),
            retention_days: settings::get_or::<u32>("retention_days", 30),
        };
        info!("Calculator enabled");
        Ok((calculator, Cmd::none()))
    }
```

`update` answers the five kinds of event the calculator gets: a copy
from a history row or the inline view, the request to continue in the
calculator view, a changed setting, the retention timer and the
"Clear history" action of its settings page:

```rust
    fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
        match event {
            GadgetEvent::Msg(Command::Copy {
                expression,
                result,
                result_type,
            }) => {
                let payload = CopyPayload {
                    expression,
                    result,
                    result_type,
                };
                match copy_method(self.history_enabled, payload) {
                    Ok(_) => Cmd::dismiss(),
                    Err(failure) => Cmd::show_message(failure),
                }
            }
            // The host writes `=` and the expression into the field, as
            // if typed, and opens the calculator view on it.
            GadgetEvent::Msg(Command::OpenCalculator(expression)) => {
                Cmd::open_view(ViewRequest::new::<CalcView>().query(expression))
            }
            GadgetEvent::SettingChanged { key, value } => {
                self.apply_setting(&key, value);
                Cmd::none()
            }
            // A timer cannot ask the launcher for anything, so a failure
            // belongs in the console.
            GadgetEvent::Msg(Command::CleanUp) => {
                match cleanup_expired_history(self.retention_days) {
                    // An open calculator view may still list the rows
                    // that went.
                    Ok(()) => notify::<CalcView>(&CalcMsg::HistoryChanged),
                    Err(failure) => error!("{failure}"),
                }
                Cmd::none()
            }
            // The settings page asked for confirmation before it sent this.
            // A failure is the message, which the page shows as the
            // action's error.
            GadgetEvent::SettingsAction(action) => match action.as_str() {
                "clear-history" => match clear_history() {
                    Ok(()) => {
                        notify::<CalcView>(&CalcMsg::HistoryChanged);
                        Cmd::none()
                    }
                    Err(failure) => Cmd::show_message(failure),
                },
                other => {
                    warn!(
                        "The settings page ran an action the calculator does not declare: {other}"
                    );
                    Cmd::show_message(format!("unknown settings action: {other}"))
                }
            },
            _ => Cmd::none(),
        }
    }
```

`stats` answers the statistics item by its id, and `query` answers a
query without a prefix with the inline view of an expression that
evaluates, or with nothing:

```rust
    fn stats(&self, request: &StatsRequest) -> Result<StatsReply, String> {
        let item = request.item.as_str();
        match item {
            "stats" => history_entry_count().map(settings_stats_reply),
            other => StatsReply::unknown_item(other),
        }
    }

    fn query(&self, request: &QueryRequest) -> (QueryResponse<Command>, Cmd<Command>) {
        let query = request.query.as_str();
        let matched_prefix = request.matched_prefix.as_deref();
        let response = match matched_prefix {
            None => heuristic_mode_search(self.heuristic_enabled, query),
            Some(_) => QueryResponse::nothing(),
        };
        (response, Cmd::none())
    }
}
```

The inline view is the value over the expression, scored 1 000. A
comparison answers `"boolean"` as its `result_type` and shows its `true`
or `false` in the accent colour (`result_content` builds the value's
`3xl` text over the expression's `sm` one):

```rust
fn heuristic_mode_search(enabled: bool, query: &str) -> QueryResponse<Command> {
    if !enabled {
        return QueryResponse::nothing();
    }
    match try_extract_math(query).map(|expr| (expr, evaluate(expr))) {
        Some((expr, Ok(result))) => {
            let copy = Command::Copy {
                expression: expr.to_owned(),
                result: result.value.clone(),
                result_type: result.result_type.to_owned(),
            };
            let actions = copy_actions(copy).secondary(
                "Open in Calculator",
                Command::OpenCalculator(expr.to_owned()),
            );
            QueryResponse::inline(
                ui::InlineTree::new(
                    RESULT_KEY,
                    result.value.as_str(),
                    result_content(expr, &result),
                )
                .with_actions(actions)
                .scored(INLINE_SCORE),
            )
        }
        _ => QueryResponse::nothing(),
    }
}
```

The inline view carries `Command::Copy { expression, result, result_type }`
in its `primary` slot, labeled "Copy to Clipboard", and in its `copy`
slot (`copy_actions`); its `secondary` slot, labeled "Open in
Calculator", carries `Command::OpenCalculator`. `update` answers the
copy message by copying the result to the clipboard and, with history
enabled, recording it in the history, and answers the other message by
opening the calculator view on the expression.

The calculator view behind `=` is a `ui::list` of `ui::list_entry` rows:
the current result first, so the search field's Return copies it, then
the history the view ranked by the query with `ui::Matcher`, each row's
expression and result lit by `Matcher::highlights`. The hint behind
a bare `=` and an expression's error stand above the list, and
`ui::empty_state` stands in the list's place while it has no row. Its
rows carry `CalcMsg::Copy` with the same fields, which the view answers
as the gadget answers `Command::Copy`.

The full source is at `gadgets/app-torchsnap-calculator/src/lib.rs`; reading
it end-to-end is the fastest way to see every piece in
context.

---

## Worked example: the Calendar gadget

`gadgets/app-torchsnap-calendar/` is a small view gadget: one view behind the prefix
`cal `, no permissions, no storage and no actions. It shows how a view
reads the host's local date, turns the text after its prefix into its
state and pages along with the query.

### Manifest

```toml
# gadgets/app-torchsnap-calendar/manifest.toml (comments left out)
[gadget]
id = "app-torchsnap-calendar"
name = "Calendar"
description = "A month calendar with ISO week numbers"
version = "0.1.0"
wasm = "calendar_gadget.wasm"
icon = "heroicons:calendar-days"
api = "0.16"

[query]
root = false

[settings]
language = "en"

[[settings-page.section]]
[[settings-page.section.item]]
type = "choice"
key = "language"
label = "Language"
description = "The language of the month and weekday names."
options = [
    { value = "en", label = "English" },
    { value = "de", label = "Deutsch" },
]
```

`root = false` spares the gadget a `query` call for every keystroke typed
without a prefix, since it answers only behind its view's prefix.

### The view

`open` reads the local date once and the language setting, and `update`
answers each change of the query by showing the month it names, while
today stays the day the view opened on:

```rust
// gadgets/app-torchsnap-calendar/src/lib.rs (excerpt)

impl View for MonthView {
    const NAME: &'static str = "month";
    const TITLE: Option<&'static str> = Some("Calendar");
    const PREFIX: Option<&'static str> = Some("cal ");

    type Context = Calendar;
    type Msg = Never;

    fn open(_: &Calendar, request: OpenRequest) -> Result<(Self, Cmd<Never>), String> {
        let now = time::local_now();
        let local = now.unix_seconds + i64::from(now.utc_offset_seconds);
        let today = DateTime::from_timestamp_secs(local)
            .expect("the host's clock lies within chrono's years")
            .date_naive();
        let texts = match settings::get_or("language", String::new()).as_str() {
            "de" => &GERMAN,
            _ => &ENGLISH,
        };
        let view = MonthView {
            today,
            month: month_of(&request.query, today),
            texts,
        };
        Ok((view, Cmd::none()))
    }

    fn update(&mut self, _: &Calendar, event: Event<Never>) -> Cmd<Never> {
        if let Event::Query(query) = event {
            self.month = month_of(&query, self.today);
        }
        Cmd::none()
    }
```

The dates come from chrono (`default-features = false`, feature `std`),
which works inside the component: `month_of` and `weeks_of` are plain
functions over `NaiveDate`, and `iso_week()` and `ordinal()` give the
week number and the day of the year. The tests set the host's clock with
`Fakes::set_local_now` and check the tree of the opened view.

The full source is at `gadgets/app-torchsnap-calendar/src/lib.rs`.
