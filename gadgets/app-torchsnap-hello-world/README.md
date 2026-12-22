# app-torchsnap-hello-world

A minimal gadget that tests the whole WASM gadget pipeline: catalog,
query and view.

## What it does

It adds a "Say Hello" entry to the launcher. Without a prefix it searches
a corpus of 50,000 generated petnames and ranks them with the launcher's
matcher. Typing `!` opens the echo view. The view shows what is typed
after it, copies it and fetches `https://example.com` in a task to show
the status and size of the answer.

## What it uses

- Entry point: `src/lib.rs`. `define_gadget!(HelloWorld, views:
  [EchoView])` exports the gadget and its view.
- Permissions in `manifest.toml`: `clipboard`, and `http` for the origin
  `https://example.com`.
- Tests: `src/tests.rs`.
