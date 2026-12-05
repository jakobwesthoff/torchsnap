---
title: "Mark the by-value builders of torchsnap-app and torchsnap-core must_use"
kind: chore
component: backend
impact: low
origin: implementation
status: needs-discussion
tags: [gpui-rewrite, tooling]
---
# Mark the by-value builders of torchsnap-app and torchsnap-core must_use

Found on 2026-11-17 by the agent that enabled the lint in torchsnap-ui (gpui-rewrite 8f0e106d). Jakob (asqr 01M7NGH6ZN9GQNNAGYB1W7YHZY, 2026-11-17) asked for it to be filed and wants more information first: what it is, what it affects, how it can be handled. Hence `needs-discussion`.

## What it is

A by-value builder method takes `self` and returns `Self`, for example `fn hidden(mut self) -> Self`. Calling it as a statement, `accessible.hidden();`, compiles and silently throws the changed value away; the setting never applies. `#[must_use]` on such a method makes the compiler warn when the result is dropped, and clippy's pedantic lint `return_self_not_must_use` (named explicitly in a crate's lint table, since pedantic lints are off by default) reports every such method that lacks the attribute. With the project's `-D warnings`, both become errors in `just lint`.

## What it affects

- Only compile-time checks: no behaviour, binary or API change. Every correct call already uses the returned value.
- torchsnap-ui has the lint since 8f0e106d; 85 builders carry `#[must_use]`.
- torchsnap-app: about 11 such methods (`launcher_notice.rs` 5, `bridge/main_thread.rs` 2, `windows/settings/page_view.rs` 2, `windows/launcher/session.rs` 1, `windows/settings/sources/host.rs` 1); counted by the agent with a search, not by clippy.
- torchsnap-core: about 28 matches of the pattern, for example in `commands/types.rs`, `network/http.rs`, `settings/mod.rs` and `wasm/logging/spans.rs`; some are test-only helpers (`clipboard/formats.rs` `with_texts`). Not checked with clippy yet.
- No dropped builder result is known in either crate; this is a guard for code still to be written.

## Options

1. Enable the lint in both crates and add the attribute where clippy reports it (the torchsnap-ui way): a mechanical change of a few dozen lines; every future builder needs the attribute or clippy fails.
2. Only add `#[must_use]` to the methods found, without the lint: no guard for new builders.
3. Leave it: a dropped builder result stays a silent bug, but none exists today.

A method whose result is meant to be ignorable can opt out with `#[allow(clippy::return_self_not_must_use)]` and a reason; the project rule prefers fixing over allowing, so that stays an exception.

## Suggested next step

Run `cargo clippy -p torchsnap-app -p torchsnap-core --all-targets -- -W clippy::return_self_not_must_use` once to get the exact list, and decide between options 1 and 2 with Jakob.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
