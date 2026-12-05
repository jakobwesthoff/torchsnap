---
title: "Update rusqlite to 0.43 with the gadget SQL confinement on an exclusive connection"
kind: refactor
component: gadget-host
origin: implementation
tags: [dependencies, gpui-rewrite]
---
# Update rusqlite to 0.43 with the gadget SQL confinement on an exclusive connection

The dependency check of 2026-12-04 kept rusqlite at 0.40.2 and rusqlite_migration at 2.6.0 (newest: 0.43.0 and 2.9.0; rusqlite_migration 2.7, 2.8 and 2.9 need rusqlite 0.41, 0.42 and 0.43). Jakob asked for a todo for every kept-back update that is possible but needs work (asqr round 197).

## Why it needs work

From rusqlite 0.41 on, `Connection::authorizer` and `Connection::progress_handler` take `&mut self` (E0596 at nine sites in `gadgets/gadget-sql/src`). The SQL confinement installs both on a shared connection today. What changes:

- The public API of `torchsnap-gadget-sql`: `restrict`, `confine_connection`, `vacuum`, `size::as_host` and `migrate::run` take `&mut Connection`.
- `BoundsGuard` in `torchsnap-storage` owns the `&mut Connection` and lends it through `Deref`/`DerefMut`.
- About 60 test call sites.
- The gadget SDK's SQL fake (`gadgets/gadget-sdk/src/testing/host.rs`, `manifest.rs`) shares an `Rc<Connection>` between handles; it needs `Rc<RefCell<_>>` and a rework of `sized`, which holds the connection while a statement runs.
- The bundled SQLite moves with rusqlite: check the gadget SQL rules (`gadget-sql`'s allowed statements, FTS5 refusal of ADR 55) against its release notes.

A partial patch that makes the root workspace compile (982 lines, including the Cargo.toml edits; the SDK fake does not compile yet) is in the logbook: `/home/jakob/playground/2026_11_25_torchsnap-rewrite-linux/design/deps-2026-12/rusqlite-0.43-partial.patch`; the report beside it has the details.

## Done when

rusqlite 0.43 and rusqlite_migration 2.9 in both workspaces, the confinement and the SDK fake on exclusive access, all gates and `just test-gadgets` green, licences of the landed versions checked.
