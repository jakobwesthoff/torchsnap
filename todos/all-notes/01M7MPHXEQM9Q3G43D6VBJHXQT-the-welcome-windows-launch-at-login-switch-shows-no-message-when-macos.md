---
title: "The welcome window's launch-at-login switch shows no message when macOS refuses"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, error-handling]
---
# The welcome window's launch-at-login switch shows no message when macOS refuses

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S2-2, at `542da996`). When macOS refuses the launch-at-login change, the welcome window's switch snaps back with no message. The General settings page shows "Launch at login could not be changed: <error>".

## Problem

`WelcomeModel` (`crates/torchsnap-app/src/windows/welcome/model.rs`) holds a `LoginItemModel`, the model the General page uses. `LoginItemModel::error()` keeps the refusal and `login_error` in `windows/settings/pages/general.rs` words it. The welcome page does not read the error, so a refusal only logs "changing launch at login failed" and puts the switch back to its earlier state.

## Impact

On first run, SMAppService may need approval. The user flips the switch on the page that promises the shortcut always works, it snaps back, and nothing says why.

## Suggested fix

The welcome shows the model's error line like the General page.

## Test

With `platform.fail("LoginItem::set_enabled")`, switching in the welcome shows the error line.
