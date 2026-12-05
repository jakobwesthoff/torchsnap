---
title: "Show the user a sentence instead of the raw error text wherever a window shows an error"
kind: improvement
component: ui
status: needs-discussion
horizon: someday
origin: review
tags: [rendering, gpui-rewrite, ux]
---
# Show the user a sentence instead of the raw error text wherever a window shows an error

In `welcome-choices-login-error-light` the error under "Launch at login" reads "Launch at login could not be changed: LoginItem::set_enabled failed: set to fail by the test". A Rust path and a test fixture phrase would look wrong to a user. The tail "set to fail by the test" comes from the test double, but the prefix is real: the platform error is shown through its `Display`. Severity: polish, confidence likely. Not compared on Linux. The red frame drawn in the picture by the review sits wrong; the red line is the error text.

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified this finding on the crop) and decided in asqr round 106 the same day.

## What the code shows (read 2026-12-01)

- The sentence is built in `crates/torchsnap-app/src/models/login_item.rs` (`failure_sentence`, around line 90: `format!("Launch at login could not be changed: {error}")`) and again in `crates/torchsnap-app/src/windows/settings/pages/general.rs` (around line 254), shown by the Welcome window and the General page.
- `{error}` is a `PlatformError::failed(operation, detail)` of `crates/torchsnap-platform`, whose text starts with the operation name, here `LoginItem::set_enabled`. The fake in `crates/torchsnap-platform/src/fake/mod.rs` (around line 267) supplies "set to fail by the test". A real macOS failure would show the same operation name with the system's detail.
- Other places show a platform error the same way, for example `SingleInstance::acquire failed: ...` (`crates/torchsnap-app/src/single_instance_tests.rs` shows the text).

## To discuss

Jakob wants the fix designed once and not as a hack with 20 places to maintain: how user-facing error text is produced from platform errors in general (a user sentence per failure, the detail in the log), and how the existing places are brought onto it. Open until that is discussed.

## Options worked out (2026-12-01, read-only study, checked by the lead)

The full paper with file:line evidence is attached: [options-2026-12-01.md](_assets/01M8RP3E3M4DV0X8271X4BQ5W5-show-the-user-a-sentence-instead-of-the-raw-error-text-wherever-a/options-2026-12-01.md). In short:

- **Why raw text reaches the user:** `SharedError`'s `Display` prints the whole cause chain (`crates/torchsnap-base/src/error.rs`) and `PortError`'s prints `message: detail` (`crates/torchsnap-app/src/ports/mod.rs`), so a plain `{error}` in a view compiles and shows it. ADR 0041 already says sentences for users are made by the view or a `sentence()` method; nothing enforces it.
- **17 places** show error text: 4 from the platform (launch at login in Welcome and General, written twice; shortcut rows, which show only the OS reason by decision; the start failure alert), 4 through `PortError`'s `Display` (settings save bar, launcher notice description, stats and action errors of settings pages, the last two logged nowhere), the update window (sentence plus "Copy details", leaking the chain in its Staging and Replace sentences and an `{error:#}` fallback), 7 gadget texts (worded for gadget authors by decision) and the install dialog's failed body (`format!("{e:#}")`).
- **A**, a sentence per error type (a trait with exhaustive matches): ~250-350 lines; `PlatformError::Failed` can only give a vague sentence, the "what" still comes from the call site; nothing stops `{error}` in a view.
- **B**, one table in the app (`enum Attempt`, `describe(attempt, &anyhow::Error)` downcasting the chain): ~200-300 lines; best for wording review; downcasts can miss silently; a central file that keeps growing.
- **C (recommended)**, the sentence is written where the failure is caught and travels with the cause: remove `impl Display` and `impl std::error::Error` from `PortError`, so `{error}` stops compiling and the compiler lists every leak; add `PortError::log_line()` for the 7 log sites; the login item keeps `Option<PortError>` built with a sentence const; views that drop the chain log it where they store it; the update crate keeps its `sentence()` with its two leaks fixed; an ADR amending ADR 0041 (errors: thiserror at crate boundaries, anyhow with context inside; numbered 0089 before the ADRs were consolidated). No new types, ~150-250 lines for a first wave (login item, `PortError` sites, update window), a second wave for install, the gadget start fallback (`lifecycle.rs`) and the start alert.
- **Questions prepared for Jakob (asqr round 132, not answered):** detail of inline errors only in the log (rec.) or "Copy details" per row; actionable OS reasons like "disk full" dropped from the save bar (rec. sentence only, a hint for known cases later); the launch-at-login sentence (proposal: "Launch at login could not be changed. You can turn it on in System Settings > General > Login Items."); the first wave's scope. Lead's technical leanings: keep the name `PortError`, no extra architecture rule, `SharedError` keeps its `Display` for now, gadget texts stay as decided.

## Evidence

- [R09, the error line with the Rust path](_assets/01M8RP3E3M4DV0X8271X4BQ5W5-show-the-user-a-sentence-instead-of-the-raw-error-text-wherever-a/R09.png) and [the whole picture](_assets/01M8RP3E3M4DV0X8271X4BQ5W5-show-the-user-a-sentence-instead-of-the-raw-error-text-wherever-a/R09-full.png) (`welcome-choices-login-error-light.png`).

## Revisit when

The next piece of work that touches how errors are worded for the user (a second place needs a readable platform error, or the error handling of the platform crate is reworked), or at the next sweep.

## Decisions

- 2026-12-01, Jakob, asqr round 106: for later (someday). His note: "ja da müssen wir dann aber diskutieren, wie wir diese dann sauber integrieren, damit wir da nicht einen ekelhaften hack mit 20 verschiedenen stellen zur pflege bauen"
- 2026-12-01, Jakob, asqr round 132 (rejected the round): "erstelle mal nen todo dafür wir ignorieren das erstmal und schauen uns das später an". The options above are kept here for that later discussion; this todo stays someday.
