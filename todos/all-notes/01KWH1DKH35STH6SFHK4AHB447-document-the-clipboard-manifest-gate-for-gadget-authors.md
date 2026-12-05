---
title: "Document the clipboard manifest gate for gadget authors"
kind: docs
component: gadget-sdk
---
# Document the clipboard manifest gate for gadget authors

A gadget that imports the `clipboard` interface needs `clipboard = true` under `[permissions]` in its manifest, or it fails to load. The published author docs, the repository's gadget guide and the WIT's package comment say so (`84dc800e6`, `cbf885986`). The `interface clipboard` doc comment itself still names no gate. The `frecency` interface needs no permission: every gadget reads its own usage history (gadget API 0.11).

## State (checked 2026-12-01, rechecked 2026-12-05)

The manifest parser has the boolean opt-ins (`clipboard`, `website-metadata`, `path-resolver`, `app-icons` and `inline-view`, in `gadgets/gadget-manifest/src/permissions/mod.rs`), and the interface gate refuses a component that imports a gated interface without its permission (`is_provisioned` in `crates/torchsnap-gadget-runtime/src/interface_gate.rs`).

Already documented:

- torchsnap-docs (branches `next` and `gpui-rewrite`): `src/content/docs/development/manifest.mdx` lists the flags, and `interfaces/imports.mdx` says "Requires permission `clipboard = true`" and "`frecency = true`" in each section.
- The WIT's package comment (`gadgets/gadget-sdk/wit/deps/host/host.wit`, lines 5-9) names `clipboard` as gated by the manifest and refused at load.
- `docs/api/gadget-development.md`: the permission table (around line 2670) lists `clipboard = true`, and the clipboard section (around line 2867) says "Needs `[permissions] clipboard = true`".

Still missing: the `clipboard` interface comment in `gadgets/gadget-sdk/wit/deps/host/host.wit` (around lines 54-69) names no gate, while `website-metadata`, `opener`, `http` and `filesystem` name theirs. The WIT feeds the SDK's rustdoc.

## Impact

A gadget author who reads only the rustdoc of the `clipboard` interface adds `clipboard::write_text`, ships without the flag, and the gadget fails to load with an interface-gate error.

## Suggested fix

One gate sentence in the `clipboard` interface comment, mirroring the `website-metadata` wording, and a note that the gate applies at load time (interface gate), not per call.

## Relations

- Relates to: [Document the host-side capability provisioning design](01KR6K1J31B0P9J2R5PVCSHEYW-document-the-host-side-capability-provisioning-design.md), which documents the host side of the same permissions
