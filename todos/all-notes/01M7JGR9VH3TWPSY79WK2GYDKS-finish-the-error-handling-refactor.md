---
title: "Finish the error-handling refactor"
kind: refactor
component: backend
origin: discussion
tags: [gpui-rewrite, error-handling]
---
# Finish the error-handling refactor

The error-handling refactor of the GPUI rewrite (ADR 0095, `docs/adr/0095-errors-thiserror-at-crate-boundaries-anyhow-with-context-inside.md`) is done for the 25 commits of its plan on branch rw-errors (2026-11-16): thiserror types at the crate boundaries, `.context()` inside, causes kept as sources, the located manifest and settings page errors (D4), the built-in gadget registration that reports instead of panicking (D5, with a test of its console record), the lints `let_underscore_must_use`, `map_err_ignore` and `unused_result_ok` in all four crates (D6) with the helpers `torchsnap_core::best_effort` and `torchsnap_ui::released`, the four expects that did not hold (clock, insecure TLS client, SQL parameters, resource table), and the CHANGELOG and `docs/development.md`. This todo keeps what the work left open.

Jakob's binding decision (asqr, 2026-11-16): user-visible error texts (system commands footer, install review, gadget-visible WIT errors, the launcher footer) keep their wording for good; context steps go only into logs and copied details, never into those texts.

## What remains

- Capability errors are not logged with their chain on the host side: the WIT conversions have no console access. A small follow-up if wanted.
- Four contexts keep the pre-refactor user-visible wording on purpose and are not a rule violation: `could not start <tool>` in `macos/bundle.rs` (codesign, osascript), `could not start open` in `macos/opener.rs`, and the `could not create`, `could not write` and `could not remove` lines of `macos/login_item.rs` (Jakob's decision of 2026-11-16 above).
- The lints do not see an `Option` dropped with `.ok()` or a result moved into a binding (`let _name = ...`). The six `.ok()` sites of 2026-11-17 were read: the unreadable icon source time is now logged, the others carry a reason or are the intended drop. A reviewer keeps checking new ones by eye (`rg '\.ok\(\)'`).
- `PortError` keeps its `detail` text next to the new `cause`, so the text is made where the error is produced and not where the view draws. Moving it to the view needs the 23 `with_detail` literal sites to change with it.
- Platform best-effort logs added by the lint commit (kill and wait of a timed-out child, unregistering hotkeys, the single instance drop) have no test: they need an OS failure.
- The two spawn failures of `codesign` and `osascript` are tested only through the shared helper `run_tool` with a program that does not exist. The three callers hard-code `/usr/bin/codesign` and `/usr/bin/osascript`, so no test makes the real tools fail to start without bending the code to take a program path.

## Decisions

- 2026-11-17, Jakob: the launcher footer keeps the trap reason of a gadget that crashes during an action, an accepted exception to the rule above, in one line: `call the gadget's execute(): wasm trap: wasm \`unreachable\` instruction executed`. The wasm backtrace goes to the console record of the call, as its field `trap`. `trapped` in `wasm/runtime/instance.rs` does this for the eight guest calls other than `enable`, and the `trapping-execute-gadget` fixture pins it. The contexts in `wasm/runtime/instance.rs` and `open a SQL handle` are imperative.
- 2026-11-17, Jakob: Settings shows only the OS reason for a refused shortcut; the chain stays in logs and copied details.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
