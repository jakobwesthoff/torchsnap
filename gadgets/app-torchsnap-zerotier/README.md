# app-torchsnap-zerotier

Manages ZeroTier networks from the launcher.

## What it does

A query is matched against the networks the local `zerotier-one` daemon
lists and the ones the gadget has seen before. An entry joins or leaves a
network, copies its id, forgets it or opens the settings. Typing a
16-character hexadecimal id offers to connect to that network. The gadget
finds the daemon's auth token by itself and has a `manual_token` setting
for when that fails.

## What it uses

- Entry point: `src/lib.rs`, with `define_gadget!(ZeroTierGadget)`.
  `src/query.rs` holds the intent detection and ranking, `src/actions.rs`
  the actions, `src/auth.rs` the token lookup, `src/history.rs` the SQL
  history and `src/api/` the daemon's HTTP API.
- Permissions in `manifest.toml`: `clipboard`, `path-resolver`, `http` for
  `http://localhost:9993` and `filesystem` read access to the known token
  and saved-networks paths.
- Storage: `[storage.sql]` with the files in `migrations/`.
- Tests: `src/tests.rs` and the `*_tests.rs` files next to each module.
