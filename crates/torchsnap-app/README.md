# torchsnap-app

The `torchsnap` binary: Torchsnap's windows and their models, over GPUI.
It is the only crate that sees core, platform and ui together, and it
connects them.

## How it works

`src/main.rs` runs the steps that come before GPUI starts (update verify
mode, the single-instance guard, the application builder). Inside GPUI's
run closure, `start::run` carries out the rest of the start order, one
owner function per step.

The windows are `Launcher`, `Settings`, `Console`, `Update` and `Welcome`
(`WindowId` in `src/shell/spec.rs`). Each lives in its own module under
`src/windows/` and imports no other window. A window implements
`WindowSpec` and registers with `shell::registry`, which opens, focuses
and closes them.

A window shows what its models hold. A model reaches core through one
trait in `src/ports/`, which takes and returns plain data and core data
types, never a GPUI type. The adapters in `src/adapters/` implement the
ports over core's handles, and they are the only place that names them.
Core runs on its own tokio runtime, so a model starts its work with
`bridge::call`, which hands back a GPUI `Task`. Work that starts on a
core thread reaches the UI through `bridge::main_thread::MainThread`.

## Getting started

1. Open a window the way the tray does.

   ```rust
   registry::open(OpenRequest::Settings { section: None }, cx)
   ```

2. To change what a window shows, find its module in `src/windows/` and
   the model it reads in `src/models/`. A model takes its port as a
   trait object, so a test gives it a fake from `src/test_support/`.

3. To let a model reach something new in core, add a method to its trait
   in `src/ports/` and implement it in `src/adapters/`.

4. Run the tests. The windows' screenshot tests sit behind a feature.

   ```sh
   cargo test -p torchsnap-app
   just test-visual
   ```

## Where to look next

- `src/start.rs`: the start order, step by step.
- `src/bridge/`: the two crossings between core's threads and the GPUI
  foreground.
- `tests/architecture.rs`: the rules that keep windows, ports and
  adapters apart.
- `docs/development.md`, "Threads, ports and adapters".
- ADR 0073: the split of the host into crates.
