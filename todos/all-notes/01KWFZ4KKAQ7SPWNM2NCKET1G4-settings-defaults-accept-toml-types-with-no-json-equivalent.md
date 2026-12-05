---
title: "[settings] defaults accept TOML types with no JSON equivalent"
kind: bug
component: gadget-host
status: needs-discussion
impact: low
---
# [settings] defaults accept TOML types with no JSON equivalent

Manifest `[settings]` defaults accept TOML datetimes, which have no JSON equivalent. Such a default reaches the gadget as an unexpected JSON object, with no diagnostic for the author. The intended behavior is undecided.

## Problem
Read in the code, rechecked on R3's branch `rw-r3async` (2026-11-20). No test pins the datetime case.

Manifest `[settings]` defaults are stored as raw `HashMap<String, toml::Value>` and documented as "arbitrary JSON-compatible types" (the `settings` field of `Manifest` in `crates/torchsnap-core/src/wasm/manifest/mod.rs`). TOML has a first-class datetime type that JSON lacks, and nothing at parse time rejects it:

```toml
[settings]
last-reset = 2026-01-01T00:00:00Z
```

That parses fine into `toml::Value::Datetime`. The consuming code is `WasmGadgetBridge::initialize_settings` (`crates/torchsnap-core/src/wasm/bridge.rs`):

```rust
if let Ok(json_value) = serde_json::to_value(toml_value) {
    settings = settings.ensure(key, json_value);
}
```

A default whose TOML-to-JSON conversion fails would be silently dropped: the `if let Ok` swallows the error and nothing is logged. For a datetime the conversion does not fail, though (read in the serde impls on 2026-11-20, not run): `toml_datetime`'s `Serialize for Datetime` writes a one-field struct, so `serde_json::to_value` returns `{"$__toml_private_datetime": "2026-01-01T00:00:00Z"}`, and that object is stored as the setting's default. A TOML `nan` or `inf` float becomes JSON `null` the same way. The gadget then reads an object (or null) where the author wrote a date (or a number), and gets no diagnostic.

## Impact
Unclear failure mode for a manifest that TOML considers valid. Low likelihood, since authors rarely put datetimes in defaults, but the behavior is currently unspecified and untested.

## Suggested fix
Either reject datetimes (and non-finite floats) at `Manifest::parse` time with a clear error, which matches the documented "JSON-compatible types", or define and test a conversion (a datetime as its RFC 3339 string). A parse test with a datetime default should pin whichever behavior is chosen. Open for Jakob: reject or convert.
