---
title: "Correct the gadget API value in the changelog and give ADR 0103 its Consequences"
kind: docs
component: project
impact: low
origin: review
tags: [gpui-rewrite, rewrite-review]
---
# Correct the gadget API value in the changelog and give ADR 0103 its Consequences

Found in the second adversarial review of the GPUI rewrite, 2026-11-20 (findings H2 and H3, range `542da996..93d8336a`). Two documentation errors the range left.

## Scope

- `CHANGELOG.md`, `[Unreleased]` > Added (around line 91): "Gadget manifests take an optional `api = "0.3"`". The host requires 0.4 (`crates/torchsnap-core/src/wasm/manifest/api.rs`, `HOST_GADGET_API = "0.4"`), every bundled manifest says `api = "0.4"`, and the same section (around 253) says gadgets are built against gadget API 0.4. A gadget author who copies the value gets the "made for an older version" refusal. Write "0.4", the value `tools/stamp-gadget-api` writes from the WIT package.
- `docs/adr/0103-take-the-bridges-foreground-from-its-queue-and-keep-ask-off-async-tasks.md` has Status, Context and Decision but no Consequences section, which `CLAUDE.md` asks of every ADR; every other ADR of the range has all four. Add one that states only what the ADR and its commits (`b906fce2`, `98274788`) support.

## Done when

The changelog entry says `api = "0.4"`, and ADR 0103 has a Consequences section with no claim its sources do not carry.
