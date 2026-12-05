---
title: "Show a reason a user can read when launch at login cannot be changed instead of the raw platform error"
kind: improvement
component: ui
status: needs-discussion
horizon: someday
origin: review
tags: [rendering, gpui-rewrite, ux]
---
# Show a reason a user can read when launch at login cannot be changed instead of the raw platform error

In `welcome-choices-login-error-light` the error under "Launch at login" reads "Launch at login could not be changed: LoginItem::set_enabled failed: set to fail by the test". A Rust path and a test fixture phrase would look wrong to a user. The tail "set to fail by the test" comes from the test double, but the prefix is real: the platform error is shown through its `Display`. Severity: polish, confidence likely. Not compared on Linux. The red frame drawn in the picture by the review sits wrong; the red line is the error text.

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified this finding on the crop) and decided in asqr round 106 the same day.

## What the code shows (read 2026-12-01)

- The sentence is built in `crates/torchsnap-app/src/models/login_item.rs` (`failure_sentence`, around line 90: `format!("Launch at login could not be changed: {error}")`) and again in `crates/torchsnap-app/src/windows/settings/pages/general.rs` (around line 254), shown by the Welcome window and the General page.
- `{error}` is a `PlatformError::failed(operation, detail)` of `crates/torchsnap-platform`, whose text starts with the operation name, here `LoginItem::set_enabled`. The fake in `crates/torchsnap-platform/src/fake/mod.rs` (around line 267) supplies "set to fail by the test". A real macOS failure would show the same operation name with the system's detail.
- Other places show a platform error the same way, for example `SingleInstance::acquire failed: ...` (`crates/torchsnap-app/src/single_instance_tests.rs` shows the text).

## To discuss

Jakob wants the fix designed once and not as a hack with 20 places to maintain: how user-facing error text is produced from platform errors in general (a user sentence per failure, the detail in the log), and how the existing places are brought onto it. Open until that is discussed.

## Evidence

- [R09, the error line with the Rust path](_assets/01M8RP3E3M4DV0X8271X4BQ5W5-show-a-reason-a-user-can-read-when-launch-at-login-cannot-be-changed/R09.png) and [the whole picture](_assets/01M8RP3E3M4DV0X8271X4BQ5W5-show-a-reason-a-user-can-read-when-launch-at-login-cannot-be-changed/R09-full.png) (`welcome-choices-login-error-light.png`).

## Revisit when

The next piece of work that touches how errors are worded for the user (a second place needs a readable platform error, or the error handling of the platform crate is reworked), or at the next sweep.

## Decisions

- 2026-12-01, Jakob, asqr round 106: for later (someday). His note: "ja da müssen wir dann aber diskutieren, wie wir diese dann sauber integrieren, damit wir da nicht einen ekelhaften hack mit 20 verschiedenen stellen zur pflege bauen"
