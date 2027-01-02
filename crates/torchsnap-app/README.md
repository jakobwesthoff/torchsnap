# torchsnap-app

This crate builds the `torchsnap` binary: the windows you see and the
models behind them, on top of GPUI. It's the one crate that sees core,
platform and ui at once, and its job is to wire them together. You'll end
up here whenever you change what a window shows or what it can ask core
for.

## How it fits together

The app starts in `src/main.rs`, which sets up a few things before GPUI
runs. Once GPUI is up, `app::start::run` takes over and works through the rest
of the start, one function per step. `src/app/` holds what belongs to the
process as a whole, such as the start order, the tray and the Dock, and
`src/logging/` the logger and crash reports.

There are five windows: `Launcher`, `Settings`, `Console`, `Update` and
`Welcome` (`WindowId` in `src/shell/spec.rs`). Each one lives in its own
module under `src/windows/` and doesn't import any other window. What
several windows draw, such as the launcher's result row, is in
`src/components/`. The welcome window builds its preview of the launcher from
these components.

A window implements `WindowSpec` and registers with `shell::registry`, which
opens, focuses and closes it.

A window only shows what its models hold. A model talks to core through
one trait in `src/ports/`, and that trait takes and returns plain data and
core types, never GPUI types. A call that opens something with a lifetime,
a search or a view, returns a handle to it instead (`SearchHandle`,
`ViewHandle`), and dropping the handle ends it. The adapters in
`src/adapters/` implement those traits over core's handles; they're the
only code that names them.

What the windows and models use that no window redraws for, such as the
jobs that decode a gadget's icons or the lookup of the user's rough location, is in
`src/services/`.

Core runs on its own tokio runtime, so there are two crossings between it
and the UI. A model starts work in core through a `BlockingPool` of
`bridge::call`, which hands back a GPUI `Task`. Work that starts on a core thread gets to the UI
through `bridge::main_thread::MainThread`.

## Making a change

To change what a window shows, find its module in `src/windows/` and the
model it reads in `src/models/`.

To let a model reach something new in core, add a method to its trait in
`src/ports/` and implement it in `src/adapters/`.

To open a window from code, do what the tray does:

```rust
registry::open(OpenRequest::Settings { section: None }, cx)
```

## Tests

A model gets its port as a trait object, so its tests hand it a fake from
`src/test_support/` instead of core. The windows have screenshot tests as
well. `just test-unit torchsnap-app` runs the crate's unit tests, the
screenshot tests included.

## Further reading

- "Where a piece of the app belongs" in
  [docs/development.md](../../docs/development.md#where-a-piece-of-the-app-belongs)
  helps you place new code.
- `src/app/start.rs` walks through the start order step by step.
- `src/bridge/` holds the two crossings between core's threads and the UI.
- "Threads, ports and adapters" in
  [docs/development.md](../../docs/development.md#threads-ports-and-adapters)
  explains the pattern behind ports and adapters.
