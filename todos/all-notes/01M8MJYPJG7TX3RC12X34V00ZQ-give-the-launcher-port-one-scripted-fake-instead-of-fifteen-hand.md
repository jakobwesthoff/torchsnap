---
title: "Give the launcher port one scripted fake instead of fifteen hand-written ones and the demo backend"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing]
---
# Give the launcher port one scripted fake instead of fifteen hand-written ones and the demo backend

Every other port of `torchsnap-app` has one fake in `test_support/` that its tests share (`FakeGadgets`, `FakeSettings`, `FakeUpdate`, `FakeShortcuts`, `FakeInstall`, `FakeConsole`). `LauncherPort` has none. Its tests carry sixteen implementations of the trait written by hand (fifteen on 2026-11-29, one more since in the docs gallery), 61 to 189 lines each, most of whose methods are the same no-ops. Beside them lives `MockLauncher`, a demo backend from the early rewrite with a fuzzy matcher and a scan of `/Applications`, which one test file still uses as an arbitrary port.

## Finding

Implementations of `LauncherPort` (`crates/torchsnap-app/src/ports/launcher.rs`, nine required methods) in test code, with the length of the `impl` block:

- `windows/launcher/tests.rs`: `TestBackend` (94), `TwoGadgetBackend` (79), `HeldSearches` (69)
- `windows/launcher/view_session_tests.rs`: `ViewPort` (189), `DefaultViewHooks` (74)
- `windows/launcher/inline_tests.rs`: `InlinePort` (85)
- `windows/launcher/jobs_tests.rs`: `Probe` (80)
- `windows/launcher/session_tests.rs`: `EmptyPort` (61)
- `windows/launcher/screenshots.rs`: `FixtureBackend` (74), `InlineFixtureBackend` (69), `ViewFixtureBackend` (84)
- `windows/launcher/screenshots/docs_gallery/rows.rs`: `RowsBackend` (about 80, added with the docs gallery)
- `models/launcher_jobs_tests.rs`: `Unreachable` (63), `HungIcons` (81), `SomeHung` (75)
- `adapters/launcher_window_tests.rs`: `CorePort` (154)

Together about 1330 lines of `impl` blocks, before the structs and their constructors. `EmptyPort` shows the shape: 61 lines to say "finds nothing": `execute` and `execute_inline` return `KeepOpen`, `icon_bytes` `None`, `open_view` `Err(Closed)`, `send` `None`, `activate` `false`, two empty bodies. A new required method of the trait means fifteen edits.

`test_support/mock_launcher.rs` (599 lines) with `mock_launcher_tests.rs` (232 lines, 12 tests):

- its module doc: "A stand-in launcher port over the real system but without `torchsnap-core`. It searches the installed apps ... and answers the way the host does: a catalog batch first, then a slower 'query gadget' batch from another thread";
- it has its own `fuzzy_match` (line 246), `url_encode` (583), `APP_DIRS` over `/Applications`, and `std::thread::sleep` of 5 ms and 120 ms per search;
- its tests check that matcher, the URL encoding and the streaming order of the mock itself;
- users: `windows/launcher/content_images_tests.rs` builds it seven times through `port()` only to have some port for `LauncherJobs::new`, and `view_session_tests.rs` imports its `ViewCall` enum. No binary, example or doc names it.

## Why it is worth less than it costs

Each hand-written port exists because a test needs one behaviour: searches that never finish, icons that hang, a second gadget, a recorded view call. The rest of each is filler the trait forces. The demo backend served the time before `torchsnap-core` was wired in; today it is 830 lines of matcher, encoder and their tests that exercise nothing of the product.

## Proposal

One `FakeLauncher` in `test_support/`, built like the other fakes: defaults that do nothing, a builder or setters for what a test scripts (the search answer per query or a held search, icon bytes or a hang, the view a prefix opens, the answer of `execute`), and a recorded call list (the `ViewCall` enum already is one). The fifteen types become constructor calls plus the two or three that need real custom logic, as closures handed to the fake.

Delete `MockLauncher` and its tests; `content_images_tests.rs` takes the fake.

A cheaper first step if the fake is too much at once: give the eight no-op methods default bodies in a test-only helper trait or a macro, so each fake states only what it changes.

What would be lost: nothing a user sees. The screenshot scenes keep their fixed content; they would pass it to the fake as data.

## Effort and risk

Medium: mechanical, but it touches the launcher's largest test files (`view_session_tests.rs` has 8748 lines). Do it file by file; each file's tests must pass unchanged. The screenshots must stay pixel-equal.

## To assess

- Which of the fifteen need behaviour a scripted fake cannot express (`ViewPort` at 189 lines, `CorePort` at 154)?
- Does any workflow still start the app against `MockLauncher` by hand? Nothing in the repository does.

Found by Fable in the review of 2026-11-29 (tests).

## Also found by Opus

I filed the same finding a minute after this one and folded it in here. Agreed on the whole; what I add:

- `view_session_tests.rs`'s `ViewPort` (189 lines) already does what `MockViews` inside the mock does: it routes prefixes to views, records every call as `ViewCall` and keeps the sink of each session for the test to drive. So the mock's view scripting and its three tests of it (`a_scripted_prefix_routes_to_its_view_and_the_longest_prefix_wins`, `view_calls_are_recorded_in_the_order_they_came`, `a_test_drives_a_session_through_its_sink`) duplicate a fake that the view tests use. `ViewPort` is the natural seed of the shared fake, and `ViewCall` should move next to it.
- `content_images_tests.rs` never calls the port: its tests count decodes on the pool. Any inert port does, so step one (delete the mock, hand that file an inert port) is a small change of its own and needs nothing from the shared fake.
- Todo `01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md` ("Switched off on Linux") plans a Linux twin of `app_icons_come_from_the_workspace`, a test of the mock. Deleting the mock removes that item; that todo needs its line removed in the same change.
- On the cheaper first step: I would not put default bodies on `LauncherPort` itself, since `CoreLauncher` would then no longer be forced to implement them. A test-only helper (a base fake whose methods a test overrides through closures) keeps the product trait strict.
- I would leave `CorePort` (`adapters/launcher_window_tests.rs`) and `HeldSearches` alone if folding them makes the fake a second launcher; they carry real state of their own.

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: medium.
- Holds exactly (15 test impls, `MockLauncher` 596 + 234 lines). Opus's points are the plan: `ViewPort` is the seed, `ViewCall` moves with it, no default bodies on the product trait, leave `CorePort` and `HeldSearches` alone.
- First step on its own: delete `MockLauncher` and hand `content_images_tests.rs` an inert port, after the image-key work in that file lands. Remove its line from `01M7H1W2BG`.
