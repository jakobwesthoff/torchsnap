---
title: "Surface actionable core errors in the launcher"
kind: feature
component: ui
---
# Surface actionable core errors in the launcher

A failed search reaches the user nowhere. `LauncherPort::search` (`crates/torchsnap-app/src/ports/launcher.rs`) returns a `SearchHandle` and no result, and the launcher's `apply_message` (`crates/torchsnap-app/src/windows/launcher/mod.rs`) handles `SearchMessage::Results` and `Done` only, so there is no path for an error. A broken search stays invisible in a release build, where the only trace is the log.

ADR 0062 already covers failed launcher actions: the footer shows the failure of an executed entry (`action_error` in the launcher, with the test `an_action_error_shows_until_the_next_key`). This todo covers what remains.

## What's needed

- Decide where a failed search shows. The footer line of ADR 0062 may be enough, or the result area needs its own state.
- Give the search path an error: a variant of the search message or a result type on the port, carrying a `PortError` (`crates/torchsnap-app/src/ports/mod.rs`, user-facing `message` plus `detail`).
- Decide for any other core error the launcher swallows which are actionable (the user can retry) and which are internal (just log). Surface only the actionable ones, through the footer error line or a new notification. `PortError` holds only a user-facing `message` and a `detail`, so it cannot tell a retryable failure from an internal one. If the launcher is to decide that, `PortError` needs a kind. That is what the Tauri-era todo for structured command errors asked for (distinguish error kinds, decide whether to retry), and its remaining part lives here.

## Affected call sites

- The search path from `LauncherPort::search` into the launcher view.
- Any other `LauncherPort` call whose failure is only logged; find them by reading what each call site does with its error.
