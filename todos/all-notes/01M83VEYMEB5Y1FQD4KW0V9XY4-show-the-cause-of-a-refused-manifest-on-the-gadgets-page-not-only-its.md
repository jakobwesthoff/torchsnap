---
title: "Show the cause of a refused manifest on the Gadgets page, not only its first line"
kind: improvement
component: gadget-host
impact: low
origin: implementation
tags: [gpui-rewrite, ux, error-handling]
---
# Show the cause of a refused manifest on the Gadgets page, not only its first line

Found on the manifest plan (2026-11-21). `LoadFailure::reason` (`crates/torchsnap-gadget-host/src/lib.rs`) gives the Gadgets page one line, and `torchsnap_gadget_manifest::chain::refusal_line` keeps only the first line of the error chain. For a TOML parse error that line says where, not why.

## Problem

Pinned in `crates/torchsnap-gadget-host/src/error_texts.rs` (read 2026-11-23; the cron schedule error that was the second example is gone with the schedules, 2026-12-03):

- A TOML parse error spans several lines. For `[permissions]\nsql_storage = true` the page shows `invalid manifest: TOML parse error at line <n>, column 1`. The cause (`unknown field `sql_storage`, expected one of `opener`, `http`, ...`) is on a later line and is dropped.

The install review shows the whole chain (`rejected` in the same file), so the author sees the cause there but not on the Gadgets page.

## Suggested fix

For a TOML error, build the line from its message and span instead of cutting the text: `toml::de::Error::message()` and `span()` give the cause and the position. Keep the rule that the page shows one line, and update the tests in `error_texts.rs`. The SDK harness words a refused manifest with the same `refusal_line`, so its failures improve with it.
