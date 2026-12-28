---
title: "Fix the always-empty migrations list in the bridge's SqlConfig"
kind: refactor
component: gadget-host
impact: low
---
# Fix the always-empty migrations list in the bridge's SqlConfig

The bridge builds its `SqlConfig` with a `migrations` list that is always empty, even for gadgets that declare migrations. The field is dead data with a misleading name, and the test-only config repeats the db-path convention, so it can drift from the production path.

## Problem
`WasmGadgetBridge::new` builds its `SqlConfig` with an
always-empty migrations vector (`WasmGadgetBridge::new` in
`crates/torchsnap-gadget-runtime/src/bridge/mod.rs`; still so on 2026-11-20):

```rust
let sql_config = match manifest.storage.as_ref().and_then(|s| s.sql.as_ref()) {
    None => SqlConfig::None,
    Some(_) => SqlConfig::Configured {
        db_path: gadget_data.join("sql").join("storage.sqlite3"),
        migrations: Arc::new(vec![]),
    },
};
```

The real migration contents travel through
`cap_requests_from_manifest` → `CapRequest::SqlStorage`
(`bridge/mod.rs`). The bridge-held `SqlConfig` is, per its
own comment, only "used by test helpers that verify
SQL lifecycle" (`sql_config_for_tests`). The
`migrations` field of `SqlConfig::Configured`
(`crates/torchsnap-gadget-runtime/src/runtime/host/sql.rs`) is therefore dead data with a
misleading name: it always says "no migrations" even for gadgets
that declare some. Both fields carry `#[allow(dead_code)]` there,
which the project's rule against silencing lints also wants gone.

There is also a second copy of the db-path convention here:
`gadget_data.join("sql").join("storage.sqlite3")` must match
whatever path the caps provisioning uses when it actually opens
the database. If the two ever diverge, the tests validate a path
production never touches.

## Impact
Misleading structure for future readers; a test-only shadow of
production config that can silently diverge from the real one.

## Proposal

Delete `SqlConfig`, the bridge's `sql_config` and `sql_config_for_tests`. No production code reads them (checked on 2026-12-26). The parameter `app_data_dir` of `WasmGadgetBridge::new` is used only to build this value and goes with it.

The tests that read it, such as `sql_config_path_isolated_by_gadget_id` in `bridge_tests/sql_tests.rs`, check a path that production does not use. `GadgetHost::build_provisioned_caps` in `crates/torchsnap-gadget-host/src/lib.rs` builds the real one. If no test there checks that two gadgets get two paths, add one.
