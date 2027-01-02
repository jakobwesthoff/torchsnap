---
title: "Let the control protocol read what a gadget view shows"
kind: feature
component: backend
horizon: next
origin: implementation
tags: [gpui-rewrite, testing, tooling]
---
# Let the control protocol read what a gadget view shows

Over the control protocol a test can open a gadget's view and press keys in it, but it cannot read what the view shows. A check of async tasks in the app on 2026-11-23 had to fall back on screenshots to see "Loading" and the fetch result in the hello-world gadget's view. Wanted for the next round of work (2026-11-23). The project rule is to prefer extending the control protocol over external probes for testing Torchsnap.

## Today

`key` presses a key in the launcher, so it reaches an open view and its slots, such as hello-world's Fetch on Cmd+Enter (ADR 217). `snapshot` names an open gadget view (`gadget_view: {gadget_id, view, title}`, `crates/torchsnap-control/src/snapshot.rs`, filled in `crates/torchsnap-app/src/windows/launcher/view.rs`) but not its content, so a status text such as "Loading" or "200, 456 bytes" is invisible to a test. `view.trace` reports the steps of a view's round trip with their times, not what the view shows. The protocol is documented on the docs site, https://docs.torchsnap.app/control-api/commands/.

## Proposal

- View content in `snapshot` or a `view` method: the open view's tree as the host validated it, at least the text of its nodes, the focused stop and the footer actions, in the same JSON style as the rest of `snapshot`.
- Tests in the control handler tests; `just test-control` gains a case that opens hello-world's view, presses a slot with `key` and checks the result in the view's content.
