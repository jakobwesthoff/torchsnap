---
title: "Let the control protocol press keys, trigger view slots and read view content"
kind: feature
component: backend
horizon: next
origin: implementation
tags: [gpui-rewrite, testing, tooling]
---
# Let the control protocol press keys, trigger view slots and read view content

The control protocol cannot press a key, trigger a view's slot (such as the hello-world gadget's Fetch on Cmd+Enter) or read what a gadget view shows. The app check of 2026-11-23 (U6 async tasks) had to fall back on synthetic key events and screenshots to see "Loading" and the fetch result. Jakob (asqr 01M842BB0P9K68NKTP8MXK5X0E, 2026-11-23) wants it for the next round: "todo für nächste runde". The project rule is to prefer extending the control protocol over external probes for testing Torchsnap.

## Today

`crates/torchsnap-control/src/handlers/mod.rs` registers `show`, `hide`, `toggle`, `dismiss`, `query`, `status`, `windows`, `info`, `snapshot` and, for the other windows, `window.open`, `window.close`, `window.snapshot` and `window.screenshot` (checked 2026-12-26); none presses a key or reads a view's content. `view.trace` reports the steps of a view's round trip with their times, not what the view shows. `snapshot` names an open gadget view (`gadget_view: {gadget_id, view, title}`, `crates/torchsnap-control/src/snapshot.rs`, filled in `crates/torchsnap-app/src/windows/launcher/mod.rs`) but not its content, so a status text such as "Loading" or "200, 456 bytes" is invisible to a test. The protocol is documented on the docs site, https://docs.torchsnap.app/control-api/commands/.

## Proposal

- `key`: press a key chord in the launcher (`{"key": "cmd-enter"}`), dispatched through the same keymap path as a real press, so Escape modes, stops and slots behave as for a user.
- `slot` (optional, if `key` is not enough): trigger a named slot of the open view or of the selected row.
- View content in `snapshot` or a `view` method: the open view's tree as the host validated it, at least the text of its nodes, the focused stop and the footer actions, in the same camelCase JSON style.
- Tests for each method in the control handler tests; `just test-control` gains a case that opens hello-world's view and checks a slot's result without a window focus.
