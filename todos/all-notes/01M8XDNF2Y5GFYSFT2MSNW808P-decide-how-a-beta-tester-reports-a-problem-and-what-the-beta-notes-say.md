---
title: "Decide how a beta tester reports a problem and what the beta notes say about it"
kind: investigation
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, logging, ux]
---
# Decide how a beta tester reports a problem and what the beta notes say about it

Found in the beta-gaps audit of 2026-12-02 (item 6, crash and bug-report path for testers). A tester who hits a problem today has no defined way to tell us. The facts, read in the code:

- The panic hook (`crates/torchsnap-app/src/crash.rs`) writes `crash.log` into the app data directory, one report for the last crash.
- A note about `crash.log` shows only in the developer console, and only while the console setting is on.
- Nothing prompts the user and nothing uploads a report.
- A hard abort (for example an abort inside wasmtime) never reaches the panic hook, so no `crash.log` exists for it. Only the log file helps then.
- The log file is `~/Library/Logs/Torchsnap/torchsnap.log` in release builds (`crates/torchsnap-app/src/file_log.rs`).

The channel is Jakob's call. This todo settles it and then builds it.

## Options

- Notes only: the beta notes name the GitHub issues page, the log file and `crash.log`, and ask testers to attach them. Costs nothing, relies on the tester finding the files.
- A "Report a problem" item (tray menu, settings window or launcher command) that opens a prefilled GitHub "new issue" URL or a mail draft with the app version, the macOS version and the last lines of the log, and that names `crash.log` when one exists. No credentials in the app. The user sees the text before sending it.
- A prompt at the next start after a crash that offers the same report.
- An endpoint on torchsnap.app that collects reports. Needs a service nobody runs yet.

## Open questions

- Which channel: GitHub issues, mail, or something else. Testers without a GitHub account decide this.
- How many log lines go into a prefilled report, and how the user reviews them, since logs can hold paths and queries (privacy).
- Whether a hard abort should leave a marker so the next start can tell the tester that the last run ended without a report.
- What the beta notes tell testers. This feeds the lead-in described in todo `01M7G9E6DZQ56V508RXWH2YQGC-finish-the-adrs-repository-docs-and-todo-sweep-after-the-rewrite.md`.

## Done when

The channel is decided and recorded (ADR or successor todo), it is built if it needs code, and the beta notes say how to report a problem and where the log file and `crash.log` live.

## Relations

- Relates to: [Submit feature requests and bug reports from inside Torchsnap](01M5CTZF8VBFP44JXYJZ2Z4NZR-submit-feature-requests-and-bug-reports-from-inside-torchsnap.md), the general in-app flow this beta decision may become the first step of
- Relates to: [Finish the ADRs, repository docs and todo sweep after the rewrite](01M7G9E6DZQ56V508RXWH2YQGC-finish-the-adrs-repository-docs-and-todo-sweep-after-the-rewrite.md), carries the beta notes lead-in
