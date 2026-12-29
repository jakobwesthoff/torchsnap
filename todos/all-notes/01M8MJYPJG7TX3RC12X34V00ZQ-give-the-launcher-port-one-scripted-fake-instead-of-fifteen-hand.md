---
title: "Give the launcher port one scripted fake instead of fifteen hand-written ones and the demo backend"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing]
---
# Give the launcher port one scripted fake instead of fifteen hand-written ones and the demo backend

Every other port of `torchsnap-app` has one fake in `test_support/` that its tests share (`FakeGadgets`, `FakeSettings`, `FakeUpdate`, `FakeShortcuts`, `FakeInstall`, `FakeConsole`). `LauncherPort` has none. Its tests and screenshot fixtures carry fifteen implementations of the trait written by hand, 38 to 87 lines each, most of whose methods are the same no-ops. Beside them lives `MockLauncher`, a demo backend from the early rewrite with a fuzzy matcher and a scan of `/Applications`, which one test file still uses as an arbitrary port.

## Finding

Implementations of `LauncherPort` (`crates/torchsnap-app/src/ports/launcher.rs`, five required methods) in test code, with the length of the `impl` block (2026-12-27):

- `windows/launcher/tests.rs`: `TestBackend` (72), `TwoGadgetBackend` (56), `HeldSearches` (46)
- `windows/launcher/view_session_tests/support.rs`: `ViewPort`
- `windows/launcher/inline_tests.rs`: `InlinePort` (62)
- `windows/launcher/jobs_tests.rs`: `Probe` (56)
- `windows/launcher/session_tests.rs`: `EmptyPort` (38)
- `windows/launcher/screenshots.rs`: `FixtureBackend` (51), `InlineFixtureBackend` (46), `ViewFixtureBackend` (62)
- `windows/launcher/screenshots/docs_gallery/rows.rs`: `RowsBackend` (55)
- `models/launcher_jobs_tests.rs`: `Unreachable` (40), `HungIcons` (58), `SomeHung` (52)
- `adapters/launcher_window_tests.rs`: `CorePort` (87)

Together about 860 lines of `impl` blocks, before the structs and their constructors. `EmptyPort` shows the shape: 38 lines to say "finds nothing": `execute` and `execute_inline` return `KeepOpen`, `icon_bytes` `None`, `open_view` `Err(Closed)`. A new required method of the trait means fifteen edits.

The calls of an open view are not part of this. `test_support/views.rs` holds one recording fake of them, `ViewRecorder`, whose handle the view tests of the launcher and of the settings page share.

`test_support/mock_launcher.rs` (486 lines) with `mock_launcher_tests.rs` (270 lines, 13 tests):

- its module doc: "A stand-in launcher port over the real system but without the host crates. It searches the installed apps ... and answers the way the host does: a catalog batch first, then a slower "query gadget" batch from another thread";
- it has its own `fuzzy_match`, `url_encode`, `APP_DIRS` over `/Applications`, and `std::thread::sleep` in its search thread;
- its tests check that matcher, the URL encoding and the streaming order of the mock itself;
- users: `views/content_images_tests.rs` builds it seven times through `port()` only to have some port for `LauncherJobs::new`. No binary, example or doc names it.

## Why it is worth less than it costs

Each hand-written port exists because a test needs one behaviour: searches that never finish, icons that hang, a second gadget, a recorded view call. The rest of each is filler the trait forces. The demo backend served the time before the host crates were wired in; today it is about 750 lines of matcher, encoder and their tests that exercise nothing of the product.

## Proposal

One `FakeLauncher` in `test_support/`, built like the other fakes: defaults that do nothing, a builder or setters for what a test scripts (the search answer per query or a held search, icon bytes or a hang, the view a prefix opens, the answer of `execute`), and a recorded call list, with `ViewRecorder` for the views. The fifteen types become constructor calls plus the two or three that need real custom logic, as closures handed to the fake.

Delete `MockLauncher` and its tests; `content_images_tests.rs` takes the fake. The helper `app_icon` of `mock_launcher.rs` moves to another file of `test_support/`, as the launcher's tests, the screenshot scenes and `models/launcher_jobs_tests.rs` call it.

A cheaper first step if the fake is too much at once: give the no-op methods default bodies in a test-only helper trait or a macro, so each fake states only what it changes.

What would be lost: nothing a user sees. The screenshot scenes keep their fixed content; they would pass it to the fake as data.

## Effort and risk

Medium: mechanical, but it touches the launcher's largest test files (`view_session_tests/` has about 9000 lines). Do it file by file; each file's tests must pass unchanged. The screenshots must stay pixel-equal.

## To assess

- Which of the fifteen need behaviour a scripted fake cannot express (`ViewPort` at 83 lines, `CorePort` at 87)?
- Does any workflow still start the app against `MockLauncher` by hand? Nothing in the repository does.

Found by Fable in the review of 2026-11-29 (tests).

## Also found by Opus

I filed the same finding a minute after this one and folded it in here. Agreed on the whole; what I add:

- `view_session_tests/support.rs`'s `ViewPort` already routes prefixes to views and opens them on the shared `ViewRecorder`. So the mock's view scripting and its three tests of it (`a_scripted_prefix_routes_to_its_view_and_the_longest_prefix_wins`, `view_calls_are_recorded_in_the_order_they_came`, `a_test_drives_a_session_through_its_sink`) duplicate a fake that the view tests use. `ViewPort` is the natural seed of the shared fake.
- `content_images_tests.rs` never calls the port: its tests count decodes on the pool. Any inert port does, so step one (delete the mock, hand that file an inert port) is a small change of its own and needs nothing from the shared fake.
- `app_icons_come_from_the_workspace` and its Linux twin `app_icons_come_from_the_desktop_file` in `mock_launcher_tests.rs` test the mock's icon path against the real platform. Deleting the mock removes both.
- On the cheaper first step: I would not put default bodies on `LauncherPort` itself, since `CoreLauncher` would then no longer be forced to implement them. A test-only helper (a base fake whose methods a test overrides through closures) keeps the product trait strict.
- I would leave `CorePort` (`adapters/launcher_window_tests.rs`) and `HeldSearches` alone if folding them makes the fake a second launcher; they carry real state of their own.

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: medium.
- Opus's points are the plan: `ViewPort` is the seed, no default bodies on the product trait, leave `CorePort` and `HeldSearches` alone.
- First step on its own: delete `MockLauncher` and hand `content_images_tests.rs` an inert port, after the image-key work in that file lands.
