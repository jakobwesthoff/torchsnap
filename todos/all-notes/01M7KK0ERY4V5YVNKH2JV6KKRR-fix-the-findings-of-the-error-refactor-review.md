---
title: "Fix the findings of the error-refactor review"
kind: bug
component: backend
impact: high
horizon: next
origin: review
tags: [gpui-rewrite, error-handling]
---
# Fix the findings of the error-refactor review

On 2026-11-17 an opus agent reviewed the whole merged diff of the error-handling refactor (ADR 0095; commits a6475d8d to 052134f1 plus 9e7b8586), at Jakob's request. Verdict: the plumbing is sound and safe to keep merged; H1 and M2 should be fixed soon. Several findings break Jakob's decision (2026-11-16 20:32) that user-visible and gadget-visible texts keep their wording, with chains only in logs and copied details: H1, M1, M3, L1, L2. Those are bugs against a recorded decision and are fixed without asking him again. Lead's scope for the fix package: H1, M1, M2, M3, L1, L2, L4, L7, L8 and the weak tests; L3 (verify the wording first, restore it if changed), L5 and L6 (style) move into [Finish the error-handling refactor](01M7JGR9VH3TWPSY79WK2GYDKS-finish-the-error-handling-refactor.md). The review follows verbatim (from the rewrite logbook `plans/errors-review-opus.md`).

### High

#### H1. A gadget no longer learns why a streamed HTTP body was refused
- Where: `crates/torchsnap-core/src/network/http.rs:458-463` (b009ee71) together with `crates/torchsnap-core/src/caps/http.rs:85-91` (d0f8bd08).
- What: b009ee71 put `.context("read the response body")` on `read_chunk()` inside `HttpResponse::bytes`. `HttpCapError::guest_message` sends a gadget only the outer message of the source (`source.to_string()`). So the outer text the guest sees changed from the size-limit sentence to the new context.
- Scenario: a gadget calls `http.fetch` with `max-body-size = 1 MiB` against a server that streams a 5 MiB chunked body (no `Content-Length`). Before: `other("response body (1048576 bytes so far) exceeds max size limit (1048576 bytes)")`, in the shape of that message. Now: `other("read the response body")`. A transport error in the middle of the body changed from `"read response chunk"` to `"read the response body"`. This breaks the binding decision that gadget-visible WIT errors keep their wording, and the gadget loses the only actionable part. No test covers it; the log notes the missing chunked mock.
- Fix: drop the context in `bytes()` (the callee already names the step), or make `guest_message` for `Other` show the root cause. Add a test with a chunked mock (`mockito` with `Transfer-Encoding: chunked`, or a raw `TcpListener`) that pins the guest text.

### Medium

#### M1. The launcher footer for a failed native open now carries "open the path:"
- Where: `crates/torchsnap-core/src/host.rs:34-39` (`HostError` messages, 4a9bbe1c), `crates/torchsnap-core/src/caps/opener.rs:33-34` (`BackendFailure(#[source] HostError)`, d0f8bd08), shown by `crates/torchsnap-app/src/windows/launcher/mod.rs:470`.
- What: the footer prints `"<title> failed: {SharedError}"`, which is the whole chain. Before, the chain under `backend failure` was the reported string, `Opener::open_path failed: ...`. Now `HostError`'s own message comes in as an extra node. The new tests pin the new text themselves (`app_launcher.rs`: `"open application: backend failure: open the path: no such bundle"`).
- Scenario: Enter on an app whose bundle was deleted. Before: `Safari failed: open application: backend failure: Opener::open_path failed: open exited with exit status: 1`. Now: `... backend failure: open the path: Opener::open_path failed: ...`. The same applies to Reveal (`reveal the path:`) and to System Settings panes (`open the URL:`). The launcher footer is on Jakob's list of texts that must keep their wording.
- Fix: keep `HostError` out of the rendered chain. One way is `OpenerError::BackendFailure` holding the `HostError`'s source, with the `HostError` variant only in the type. Another is to word the footer from `HostError::reported()`. Re-pin the two tests on the old text.

#### M2. Log and stderr lines print typed errors with `{}` and lost their cause
Since 324e35eb and aff0c431, `PlatformError` and `ShellError` no longer put the cause in `Display`. These sites were not converted to `Chain`/`{:#}`, so they now print only the outer message:
- `crates/torchsnap-app/src/single_instance.rs:82,87,101`: `report(&format!("cannot claim the single-instance endpoint: {error}"))`. When the app refuses to start (exit 1), stderr reads `torchsnap: cannot claim the single-instance endpoint: SingleInstance::acquire failed` with no reason. This is the only channel because the logger is not up yet.
- `crates/torchsnap-app/src/shell/registry.rs:201`: `log::warn!("{error}")` for every failed `open`. For `ShellError::OpenFailed` (the GPUI error is now its source) the log reads `the Settings window did not open` and nothing else. About ten callers now `best_effort::discard` the result "because open logs its own failure", so the cause is recorded nowhere.
- `crates/torchsnap-app/src/shell/present.rs:104`, `crates/torchsnap-platform/src/macos/mod.rs:67`, `crates/torchsnap-app/src/adapters/control_host.rs:84`, `crates/torchsnap-app/src/adapters/bundle_swap.rs:70`: the same pattern with `PlatformError`.
- Fix: `Chain(&error)` at each site. A grep for `\{(error|e)\}` in format strings, checked against types with a `#[source]`, finds them. Add one test per changed site, at least for `registry::open` and the single-instance report.

#### M3. The update window's sentences contain the platform chain, and some changed
- Where: `crates/torchsnap-core/src/updates/backend.rs:286-308`. `sentence()` for `Staging` and `Replace` embeds `Chain(source)`. The changed sources are `StagingDirectory` (`engine.rs:93`), the contexts in `macos/bundle.rs` (2fe19df3) and `macos/login_item.rs` (00496c65).
- What: 92a97cb0, its log and the CHANGELOG ("The sentences the windows show are unchanged") say only the copied detail changed. The window sentence of these two variants is built from the same chain, so every context added below now appears in the window:
  - A staging directory that cannot be created: before `Torchsnap could not prepare the update: /Applications: Permission denied (os error 13)`, now `... prepare the update: create a staging directory in /Applications: Permission denied ...`.
  - No staging root: the new `read the volume of <path>:` step appears in the sentence.
  - The administrator path with an unreadable requirement: `Torchsnap could not replace itself: read the designated requirement of the running app: <stderr>`.
  - Settings, General: `Launch at login could not be changed: LoginItem::set_enabled failed: write <plist>: ...`, where it used to say `could not write <plist>: ...`.
- The tests could not see this. `updates::tests` and `engine/tests.rs` build `Replace`/`Staging` from string sources (`"Operation not permitted".into()`), which have no chain.
- Fix: decide which way it goes. Either the sentence uses a stable text (the root cause, or the outer message of the first foreign cause) and the chain stays in `detail()`. Or the change is accepted, and then the CHANGELOG line and the 92a97cb0 claim need correcting. In both cases, add a characterization test that runs a contexted `anyhow` source through `sentence()`.

### Low

#### L1. Two more guest-visible texts changed
- `crates/torchsnap-core/src/wasm/source.rs:470` (1cc5f970): `assets.read`/`exists` send `{e:#}` to the guest (`host/assets.rs:23`). A damaged archive used to give `archive lookup for \`x\` failed: <zip error>` and now gives `look up \`x\` in the archive: <zip error>`.
- `crates/torchsnap-platform/src/macos/opener.rs` (246f0717): `could not start open: <io>` is now `start open: <io>`. It reaches the guest through `HostError::reported()`. This needs `/usr/bin/open` to be missing, so it is rare.
- Fix: keep the old literals, or record both as deliberate exceptions to the binding decision.

#### L2. A failed hotkey manager is wrapped twice, and Settings names the platform call
- `crates/torchsnap-platform/src/macos/hotkeys.rs:90-99` wraps the `PlatformError` from `with_manager("Hotkeys::replace")` in a second `PlatformError::failed("Hotkeys::replace", Arc<..>)`. `refusal()` (`adapters/host_services.rs:130`) removes only the outer one. Settings then shows `(Hotkeys::replace failed: <reason>)`, which goes against the 2026-11-17 decision ("only the OS reason") and against `refusal`'s own doc comment. A `Chain` log line prints `Hotkeys::replace failed: Hotkeys::replace failed: ...`. The text matches what was shown before the refactor, so this is not a regression, but the new decision is not met. The fake cannot build this case, so the host_services test never reaches it.
- Fix: share the inner source, `Arc::new(source)` of the manager error, not the whole `PlatformError`.

#### L3. `into_anyhow` moves `root_cause()` deeper (unverified exact text)
- 1cc5f970 replaced `anyhow!("compile WASM component: {e}")` (a single node) with `into_anyhow(e).context(..)`. `acquire_or_explain` (`cached_component.rs:194-202`) builds `"{name} could not be compiled: {root_cause}"`, so the user line loses the `compile WASM component:` part and shows wasmtime's innermost cause instead. The text Settings and the launcher notice show for a broken component changes. Its exact new wording depends on how deep wasmtime's chain goes, which I did not run. Each `calling gadget X(): {e}` site in `instance.rs` now prints wasmtime's whole chain, where it used to print only the outer message, and that shows in the footer for a trap during execute.
- Fix: decide whether this is wanted, then pin it with a test on `acquire_or_explain` against the not-a-component bytes.

#### L4. `map_err_ignore` is sidestepped with named bindings, and one cause is never recorded
- Seven sites rename `|_|` to `|_name|`, which the lint does not see, and carry no `#[expect]`: `updates/engine.rs:278,386` (`_unreadable`), `settings/keys.rs:128` (`_serde_error`), `updates/feed.rs:201`, `macos/app_discovery.rs:317`, `bridge/call.rs:32`, `bridge/main_thread.rs:179`. The two in `engine.rs` matter. A `locate()` failure becomes `LocationProblem::NotInBundle`, and the app adapter (`bundle_swap.rs:70`) logs it at debug with `{error}` and no cause (M2). The real reason why the running copy is "not in a bundle" is therefore recorded nowhere.
- Fix: log the `locate` error with `Chain` in the adapter (one place covers both engine sites). For the others, either `#[expect(clippy::map_err_ignore, reason = ..)]` with `|_|` as ADR 0095 says, or a sentence in the ADR that allows named bindings.

#### L5. The refactor added local closures that build errors
ADR 0095 says "No local closure and no ad-hoc helper builds an error". The refactor commits wrote these: `wasm/manifest/settings_page.rs:211,284` (25d8b14b), `wasm/manifest/api.rs:24` and `wasm/manifest/paths.rs:26` (5f8fc4d7), `updates/engine.rs:237` and `updates/feed.rs:193` (92a97cb0), `macos/bundle.rs:159` (`let found = || -> anyhow::Result<..>`, 2fe19df3). Fix: constructors on the error types, or an amendment to the rule.

#### L6. Context wording
1cc5f970 rewrote eight `"calling gadget X()"` contexts in `wasm/runtime/instance.rs` and kept the gerund. 0e637b68 added `.context("too many open SQL handles")` (`host/sql.rs`), which is not an imperative step (`"open a SQL handle"`). Neither is matched by the todo's regex `while|reading|resolving`.

#### L7. A failed favicon key query still empties the favicon store, and a test now pins it
`network/website_metadata/cache.rs:131-139` returns an empty key list on a query error, and `mod.rs:334-335` passes it to `favicons.cleanup`, which deletes every favicon. The behaviour is older than the refactor, but 10dcffb6 added `a_failed_eviction_logs_both_statements_and_keeps_no_favicon_keys`, which makes it the expected result. Fix: return `Option`/`Result` and skip the cleanup on error.

#### L8. `ignore_released<T>` also swallows an inner `Result`
`torchsnap-ui/src/released.rs` accepts any `T`, so `ignore_released(this.update(cx, |..| fallible()))` drops the inner `Result` without a lint. No current site does this; I checked the closures in f89f0560 and 9e7b8586. Fix: bound it, for example `T: NotResult`, or take `gpui::Result<()>`.

### Tests that do not test what they claim
- The update sentence and detail tests (`updates/mod.rs`, `engine/tests.rs`, `update/commands.rs`) build sources from plain strings, so they cannot see M3.
- `adapters/host_services.rs` `a_refused_shortcut_reports_the_reason_of_the_os` uses the fake's single-level string source and never reaches the shared-manager path (L2).
- `test_support/mock_launcher.rs` `a_failed_action_keeps_the_platform_error_as_its_cause` tests the mock. The production `CoreLauncher::execute` change (`adapters/launcher.rs`) has no test.
- `best_effort.rs` `a_leftover_that_cannot_be_removed_is_logged_with_the_cause` only asserts the `"cannot remove "` prefix. It would pass with the cause dropped.
- `host/sql.rs`: `a_gadget_that_opens_handles_without_end_gets_an_error_not_a_panic` (up to 2M iterations under `catch_unwind`) is covered by the next test, which also proves the refusal. Both cost a full table fill. One is enough.
- `app_launcher.rs` and `system_preferences.rs`: the new text assertions pin the changed footer text (M1). They catch a change, but they agree with the regression.

### Verdict
The plumbing itself is sound. `SharedError` identity equality causes no redraw or dedupe problems at the comparison sites I found (`models/shortcuts.rs:43`, `models/update.rs:80`, `models/install.rs`). Send/Sync and size are fine, D5 works, and no new panic or changed `?` control flow turned up. It is safe to keep merged.

The behaviour changes run against the stated rules:
- Fix soon: H1 (a guest-visible text lost its content), M2 (start-failure stderr and window-open failures now have no cause anywhere; mechanical fix), M1 (footer wording, which Jakob protected).
- Decide soon: M3 (either fix `sentence()` or correct the CHANGELOG, which currently states something false).
- Low items: batch into the existing todo.

## Relations

- Relates to: [Finish the error-handling refactor](01M7JGR9VH3TWPSY79WK2GYDKS-finish-the-error-handling-refactor.md), the refactor these findings are about
