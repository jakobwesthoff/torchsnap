---
title: "The welcome window's launch-at-login switch fails silently and can race"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, error-handling, concurrency]
---
# The welcome window's launch-at-login switch fails silently and can race

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S2-2, at `542da996`). The welcome window has its own copy of the launch-at-login toggle. When macOS refuses the change, the switch snaps back with no message, and two quick toggles can leave the OS state opposite to the switch. The General settings page uses `LoginItemModel` and gets both right.

## Problem

`crates/torchsnap-app/src/windows/welcome/model.rs`, `set_launch_at_login` (around line 139-160): on error it only logs `launch at login did not change` and puts the switch back. The General page shows "Launch at login could not be changed: <error>" (`windows/settings/pages/general.rs`, around lines 205-211 and 316).

A newer request replaces `login_task`, which drops the outer task, but a `set_enabled` already running on the background executor cannot be stopped. On then off quickly can run `set_enabled(true)` and `set_enabled(false)` at the same time with an undefined final state. `LoginItemModel::set` (`models/login_item.rs`, around line 116) refuses while a change is in flight. Read in the code (2026-11-17).

## Impact

On first run, SMAppService may need approval. The user flips the switch on the page that promises the shortcut always works, it snaps back, and nothing says why.

## Suggested fix

The welcome uses `LoginItemModel` and shows its error line like the General page; delete the private copy.

## Test

With `platform.fail("LoginItem::set_enabled")`, switching in the welcome shows the error line. With a blocking fake, two quick toggles give serialized calls and a final state equal to the switch.
