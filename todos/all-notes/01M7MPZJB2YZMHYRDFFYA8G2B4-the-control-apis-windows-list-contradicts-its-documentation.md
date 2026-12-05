---
title: "The control API's windows list contradicts its documentation"
kind: bug
component: backend
impact: low
origin: review
tags: [gpui-rewrite, rewrite-review, api-design]
---
# The control API's windows list contradicts its documentation

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O2-5, at `542da996`). The `windows` command of the control API answers differently from what `docs/control-api.md` and a registry comment say.

## Problem

`docs/control-api.md` (around lines 218-245) promises the list "sorted by label", but `registry::list` (`crates/torchsnap-app/src/shell/registry.rs`, around 493-513) iterates a `BTreeMap` keyed by `WindowId` in enum order (`shell/spec.rs` around 17-23: Launcher, Settings, Console, Update, Welcome, with labels main, settings, devtools, update, welcome), so `devtools` comes after `main` and `settings`; core's handler passes it through unsorted (`handlers/windows.rs` around 20). The doc's example shows the hidden launcher (`main`, visible false) and a non-empty title "Torchsnap Settings", while the text above says the launcher is listed only while shown and every title is empty (code: `title: String::new()`, `visible: true`, around 505-506). The doc comment at `registry.rs` around 493 says the list excludes the launcher; the code includes it. Read in the code (2026-11-17).

## Impact

A harness or script written from the doc (sorted output, or waiting for `main` with visible false) gets different data; the comment misleads the next person editing `list`.

## Suggested fix

Sort by label in `registry::list`, fix the doc example (only open windows, empty titles) and the comment ("the open windows, the launcher included while it is shown").

## Test

Control host test opening Console and Settings: the labels are `["devtools", "settings"]`.
