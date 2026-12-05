---
title: "Weigh three settings the rewrite added against one fixed behaviour each: the Escape key modes, Show in Dock and the log file level"
kind: investigation
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, ux, config]
---
# Weigh three settings the rewrite added against one fixed behaviour each: the Escape key modes, Show in Dock and the log file level

The rewrite added three user settings that no released version has. Each one turns a behaviour into a choice, and each choice has code, a settings row, a description and tests for every value. This todo lists what each costs and what one fixed behaviour would be, so Jakob can keep the ones he wants on purpose.

## Finding

All three are in `[Unreleased]` of `CHANGELOG.md` and absent from 0.16.0.

- **Escape key** (`launcher.escape`, three modes). `crates/torchsnap-settings/src/keys.rs:186-218` (`EscapeMode::Clear`, `Prefix`, `Close`); `crates/torchsnap-app/src/windows/launcher/escape.rs` (106 lines): "the user's Escape setting picks one of three tables", and the footer's Escape hint follows the same function; a select with an explaining text and an example on the General page; `escape_tests.rs` (92 lines) covers the tables.
- **Show in Dock** (`showInDock`). `crates/torchsnap-app/src/dock.rs` (390 lines, `dock_tests.rs` 684): the activation policy switches between Accessory and Regular at run time, and with it come a menu bar (Torchsnap, Launcher, Edit and Window menus, 17 commands), a Dock menu with labels of its own, a click on the Dock icon that shows the launcher, and a hide guard for Cmd+H.
- **Log file level** (`logFile.level`, five levels). `keys.rs:118-182` (`FileLevel`), `file_takes` in `crates/torchsnap-app/src/log.rs`, a select on the Developer page with the file's path, the rule that a dependency never goes below warn whatever the choice; 37 lines in four production files name the type.

## Why it is worth less than it costs

- Escape: the three modes differ in whether the first press on a non-empty field clears all of it, clears to the prefix, or closes. A launcher has to pick one; the default ("Clear") is the common one. The other two serve a preference, and each added view or overlay has to be thought through three times.
- Show in Dock: a launcher lives in the menu bar's tray and behind a shortcut. The Dock mode makes it a regular app with menus that mostly repeat the tray, for users who want a Dock icon or a Cmd+Tab entry. It is the largest of the three by far, and it adds a second set of app states (hidden, no window visible) to every window.
- Log file level: the file exists so that "a failure in the field leaves a trace" (ADR 0087 [write records at the chosen level to a log file in release builds]). Warn and error do that. Debug and trace in the file serve the maintainer when a user is asked to reproduce a problem; an environment variable at launch would serve the same rare case without a settings row.

None of the three is expensive alone. Together they are roughly 500 production lines and 800 test lines, and a standing multiplier on later changes.

## Proposal

Per setting, decide:

- Escape: keep one behaviour ("Clear": empty the field, then go back or close). Delete `EscapeMode`, the setting and its row; `escape_outcome` loses one `match`.
- Show in Dock: remove, or keep. If it goes, `dock.rs` shrinks to nothing and the tray is the only menu.
- Log file level: fixed at warn; `TORCHSNAP_LOG_LEVEL=debug` (or the existing developer console) for an investigation.

What would be lost: three choices some users would make differently. Since nothing of this is released, nobody loses a setting they have.

## Effort and risk

Small for Escape and the log level, medium for the Dock (menus, activation policy, tests, screenshots of the General page). Settings stored by development builds are ignored when their key goes.

## To assess

- Which of the three did Jakob ask for himself, and for what use? Those stay.
- Does anything depend on the Regular activation policy besides the setting (a debugging aid, VoiceOver, window switching)?

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: decide, three questions. Holds; none of the three keys exists at v0.16.0.
- Questions for Jakob: (1) Escape: keep the three modes or fix it at "Clear"? (2) Show in Dock: keep or remove (removes `dock.rs` and the menu bar)? (3) Log file level: keep the setting or fix the file at warn with an environment variable for investigations?
- Overlaps 01M8MKT9Z8 (the log level row) and 01M8MKNRW4 (the Dock menu).
