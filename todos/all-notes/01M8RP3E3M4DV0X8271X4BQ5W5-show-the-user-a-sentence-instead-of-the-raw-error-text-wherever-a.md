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

In `welcome-choices-login-error-light` the error under "Launch at login" reads "Launch at login could not be changed: LoginItem::set_enabled failed: set to fail by the test". A Rust path and a test fixture phrase would look wrong to a user. The tail "set to fail by the test" comes from the test double, but the prefix is real: the platform error is shown through its `Display`. Severity: polish, confidence likely. Not compared on Linux.

Seen in the macOS references on 2026-12-01.

## What the code shows (read 2026-12-01)

- The sentence is built in `crates/torchsnap-app/src/models/login_item.rs` (`failure_sentence`, around line 90: `format!("Launch at login could not be changed: {error}")`) and again in `login_error` in `crates/torchsnap-app/src/windows/settings/pages/general.rs`, shown by the Welcome window and the General page.
- `{error}` is a `PlatformError::failed(operation, detail)` of `crates/torchsnap-platform`, whose text starts with the operation name, here `LoginItem::set_enabled`. The fake in `crates/torchsnap-platform/src/fake/mod.rs` (`record`) supplies "set to fail by the test". A real macOS failure would show the same operation name with the system's detail.
- Other places show a platform error the same way, for example `SingleInstance::acquire failed: ...` (`crates/torchsnap-app/src/app/single_instance_tests.rs` shows the text).

## To discuss

The fix is to be designed once and not as a hack with 20 places to maintain: how user-facing error text is produced from platform errors in general (a user sentence per failure, the detail in the log), and how the existing places are brought onto it. Open until that is discussed.

### Questions for the research

Showing a sentence without the internals means that some code has to recognise a failure and choose the words for it. That mapping is the hard part, and it needs a clean form before anything is built.

- How do other desktop apps, Rust ones first, turn a low-level failure into a text for the user, and where does the mapping live?
- Are there crates for it that fit `thiserror` and `anyhow`, with a licence we may use? What would they replace, and what would they add?
- Is the structure of ADR 103 still right for this? An error could carry its kind, a sentence for the user and the detail for the log apart from each other. A change there is allowed.
- How does a reason the user can act on, such as a full disk or a missing permission, stay visible without a list of special cases in every window?
- How does a new error get its sentence, so that a forgotten one is noticed when building or testing?

The options below were worked out before this research. They are a starting point, not a shortlist.

## Options worked out (2026-12-01)

In short:

- **Why raw text reaches the user:** `SharedError`'s `Display` prints the whole cause chain (`crates/torchsnap-base/src/error.rs`) and `PortError`'s prints `message: detail` (`crates/torchsnap-app/src/ports/mod.rs`), so a plain `{error}` in a view compiles and shows it. ADR 103 already says sentences for users are made by the view or a `sentence()` method; nothing enforces it.
- **17 places** show error text: 4 from the platform (launch at login in Welcome and General, written twice; shortcut rows, which show only the OS reason by decision; the start failure alert), 4 through `PortError`'s `Display` (settings save bar, launcher notice description, stats and action errors of settings pages, the last two logged nowhere), the update window (sentence plus "Copy details", leaking the chain in its Staging and Replace sentences and an `{error:#}` fallback), 7 gadget texts (since worded as sentences for the user, ADR 216) and the install dialog's failed body (`format!("{e:#}")`).
- **A**, a sentence per error type (a trait with exhaustive matches): ~250-350 lines; `PlatformError::Failed` can only give a vague sentence, the "what" still comes from the call site; nothing stops `{error}` in a view.
- **B**, one table in the app (`enum Attempt`, `describe(attempt, &anyhow::Error)` downcasting the chain): ~200-300 lines; best for wording review; downcasts can miss silently; a central file that keeps growing.
- **C (recommended)**, the sentence is written where the failure is caught and travels with the cause: remove `impl Display` and `impl std::error::Error` from `PortError`, so `{error}` stops compiling and the compiler lists every leak; add `PortError::log_line()` for the 7 log sites; the login item keeps `Option<PortError>` built with a sentence const; views that drop the chain log it where they store it; the update crate keeps its `sentence()` with its two leaks fixed; an ADR amending ADR 103 (errors: thiserror at crate boundaries, anyhow with context inside). No new types, ~150-250 lines for a first wave (login item, `PortError` sites, update window), a second wave for install, the gadget start fallback (`lifecycle/start_stop.rs`) and the start alert.
- **Open questions:** detail of inline errors only in the log (rec.) or "Copy details" per row; actionable OS reasons like "disk full" dropped from the save bar (rec. sentence only, a hint for known cases later); the launch-at-login sentence (proposal: "Launch at login could not be changed. You can turn it on in System Settings > General > Login Items."); the first wave's scope. Technical leanings: keep the name `PortError`, no extra architecture rule, `SharedError` keeps its `Display` for now. The gadget texts are done (ADR 216).

### Where the text is made today

- Launch at login: `failure_sentence` in `crates/torchsnap-app/src/models/login_item.rs`, and the same sentence again in `crates/torchsnap-app/src/windows/settings/pages/general.rs`.
- Through the `Display` of `PortError`: the save bar in `windows/settings/view.rs`, the description of the notice in `windows/launcher/components/notice_bar.rs`, and the stats and action errors of a settings page in `windows/settings/page_view/stats.rs` and `actions.rs`, whose text is a finished sentence (all in `crates/torchsnap-app/src/`).
- Update window: `InstallError::sentence` in `crates/torchsnap-updates/src/backend.rs` puts the cause into the sentences for `Staging` and `Replace`. `failure_sentence` in `crates/torchsnap-updates/src/lib.rs` falls back to `{error:#}`.
- Install dialog: `Body::Failed` in `crates/torchsnap-app/src/windows/settings/install/modal.rs` shows the `format!("{e:#}")` of `crates/torchsnap-install/src/queue.rs`.
- A gadget that did not start: `shown_reason` in `crates/torchsnap-gadget-host/src/lifecycle/start_stop.rs` falls back to `{error:#}` when the gadget gave no message of its own.
- The app did not start: `failure_line` in `crates/torchsnap-app/src/app/start.rs`.

### Order of work for C

1. The login item, with its tests and the references `welcome-choices-login-error-*`.
2. Remove `Display` and `Error` from `PortError`. The compiler then lists the places above and the log lines in `models/gadgets.rs`, `models/install.rs` and `models/settings.rs`, which move to `log_line()`. The settings page logs its stats and action failures where it stores them. The references `settings-save-failed` and `launcher-save-failed` change.
3. The two sentences and the fallback of the update window.
4. A second wave: the install dialog, `shown_reason` and the start alert.

The shortcut rows, which show only the system's reason, stay as decided. The texts of the gadgets and of a failed view, statistic or settings action are sentences since ADR 216, which leaves the reason behind the colon as it arrives. When the host refuses the tree of a view, that reason is `Refusal::detail` (`gadgets/gadget-ui-host/src/report.rs`), which names paths and keys for the gadget's author; decide with the rest what the user reads there. The main cost of C is that a reason the user could act on, such as "disk full", disappears from the window. It stays in the log.

## Evidence

- The whole scene, with the Rust path in the red error line, is the reference picture `welcome-choices-login-error-light.png` in `crates/torchsnap-app/tests/references/`.

## Revisit when

The next piece of work that touches how errors are worded for the user (a second place needs a readable platform error, or the error handling of the platform crate is reworked), or at the next sweep.

## Decisions

- 2026-12-01: for later (someday). How to integrate this cleanly has to be discussed then, so that it does not become an ugly hack with 20 different places to maintain.
- 2027-01-01, maintainer: removing the internals needs a mapping from errors to sentences, and that needs its own discussion, after a look at how other apps do it and at libraries. The structure of our errors may change for it. Not to be started before that discussion.
- 2026-12-01: the open questions above are not answered; the matter is left for now and looked at later. The options above are kept here for that later discussion; this todo stays someday.
