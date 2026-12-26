---
title: "Stop the ZeroTier gadget storing and modelling data it never reads"
kind: refactor
component: gadgets
origin: review
tags: [cleanup, simplification]
---
# Stop the ZeroTier gadget storing and modelling data it never reads

One reviewer of the cleanup review of 2026-12-26 found that the ZeroTier gadget reads, models and stores much that nothing uses. Read in the code, not tried. Changes only the gadget.

## What nobody reads

- **History columns.** `HistoryRow` (`gadgets/app-torchsnap-zerotier/src/history.rs`) has six fields. The code uses `id` and `name`. One test reads `last_status`. `first_seen`, `last_seen` and `last_snapshot` are read into the struct and never looked at. The `ORDER BY last_seen` has no effect, as `merge_live_and_known` puts the rows into a `HashMap`.
- **Network fields.** In `api/types.rs`, `Network` models `network_type`, `mac`, `port_device_name`, `mtu`, the four `allow_*` flags, `routes` and `dns`. They only feed the JSON of `last_snapshot`. Because of them `actions::connect` fills a placeholder with ten empty values. The module's comment says that only consumed fields are modelled.
- **Token source.** `Runtime::auth` is written and never read. The code asks only whether the source is `TokenSource::None`; `AutoDetected` and `ManualPaste` are never told apart.
- **Node status.** The fields of `Status` are read only by its own parsing test. The gadget needs to know whether the daemon answered.

## Target

`Network` keeps `id`, `name`, `status` and `assigned_addresses`. `Route` and `Dns` go. `HistoryRow` keeps `id` and `name`. The token lookup returns `Option<String>`. `upsert_observed` stops writing `last_snapshot` and `last_status`.

One effect comes with it: `store_poll` compares whole `Network` lists to decide whether to search again. With fewer fields, a change of a route no longer causes a search whose rows look the same.

## Watch out

- Leave the table as it is. Both columns are nullable, and a migration to drop them buys nothing. Old snapshots stay in existing databases; if they should go, that is one `UPDATE` in a second migration. A snapshot holds the MAC address and the routes of a network, which speaks for clearing it.
- `client.status()` parses the body today, so an answer 200 with a body that does not parse counts as "daemon unreachable". A check of the status code alone would accept it. Either is fine; decide it on purpose.
- The comment on `upsert_observed` says the gadget needs no wall clock import. Its caller passes `time::now_unix_ms()`. Correct it.

## Tests

`tests.rs`, `types_tests.rs` and `query_tests.rs`. The assertion on `last_status` after a join becomes one on the row and its name.

## Against it

The snapshots might serve a later feature, such as showing routes. None is planned, and the daemon still has the data.

Effort: small.
