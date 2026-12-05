---
title: "Surface a ZeroTier daemon that stops after its token was validated"
kind: bug
component: gadgets
tags: [error-handling]
---
# Surface a ZeroTier daemon that stops after its token was validated

When the ZeroTier daemon stops after the zerotier gadget has validated its token, the gadget keeps showing every remembered network as "Connect", with no warning. Activating one closes the launcher and starts a join against the dead daemon, whose failure only reaches the gadget's console. The reverse case, a daemon that starts after the gadget, is handled by the auth retry. Read in the code of the R3 branch (`rw-r3async`, commit `807d43d3`, which moved the gadget onto async tasks) on 2026-11-20, not reproduced.

## Problem

All in `gadgets/zerotier/src/lib.rs`:

- `auth_retry_due` returns `false` once `auth_state` is `AuthState::Validated`, so the token is never checked again.
- A failed poll lands in `store_poll` through `Command::Polled(Err(..))`. It stores the `Err` in `NetworkList::latest` and asks for `refresh_search` once, but leaves `auth_state` at `Validated`.
- `current_live_state` turns a failed poll into an empty list, so `merge_live_and_known` shows each network of the history table as `KnownOnly` with a "Connect" action.
- `failure_entry` looks only at `auth_state`, which is still `Validated`, so no "ZeroTier daemon not running" entry appears.
- The test `a_poll_that_fails_shows_the_remembered_networks_and_asks_for_a_search_once` pins this behaviour: after a failed poll the query `home` lists `home · Connect to ZeroTier Network`.
- Activating such a row runs `apply_change` in a task. It reads `list_networks` again, treats a failure as "not joined", and the join fails; the launcher closed at Enter (O4 of the gadget API plan), so the user only sees the `error!` record "ZeroTier change failed" in the console.

## Suggested fix

Let a failed poll downgrade the auth state:

- In `store_poll`, on `Err`, set `runtime.auth_state` to `AuthState::DaemonUnreachable`. `failure_entry` then shows the daemon entry for ZeroTier queries, and `auth_retry_due` starts the 5 s retry, whose successful `check_auth` sets `Validated` again.
- Optionally report the stop with `Cmd::report_problem`, which R3 added, so the gadget's Settings card says the daemon is not running; clear it again once a poll succeeds.

The 1 s `DEFAULT_TTL` of the poll (`gadgets/gadget-sdk/src/cache.rs`) already bounds how often the daemon is asked.

## Tests

With the SDK harness, as the existing tests do: start validated, answer a poll with `Err(HttpError::Timeout)`, then assert that `titles(&gadget, "home")` is the "ZeroTier daemon not running" entry and that the next search after `AUTH_RETRY_INTERVAL` starts an auth check. Rewrite `a_poll_that_fails_shows_the_remembered_networks_and_asks_for_a_search_once` to the new behaviour.
