# app-torchsnap-bangs

DuckDuckGo bang shortcuts for quick web searches.

## What it does

The gadget finds a bang such as `!g`, `!yt` or `!crates` anywhere in the
query and shows one entry that opens the service's URL with the remaining
search terms. The bang database lives in the gadget's SQL storage. The
first enable fills it from `assets/bang.json` inside the gadget archive
and starts a refresh from DuckDuckGo's download. The settings page has a
"Refresh bang database" action for a refresh on demand.

## What it uses

- Entry point: `src/lib.rs`, with `define_gadget!(BangsPlugin)`.
- Permissions in `manifest.toml`: `clipboard`, `website-metadata`,
  `opener` for `https` and `http`, and `http` for
  `https://duckduckgo.com`.
- Storage: `[storage.sql]` with `migrations/001_init.sql`.
- Tests: `src/tests.rs`.
