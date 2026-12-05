---
title: "Document the clipboard manifest gate for gadget authors"
kind: docs
component: gadget-sdk
---
# Document the clipboard manifest gate for gadget authors

A gadget that imports the `clipboard` interface needs `clipboard = true` under `[permissions]` in its manifest, or it fails to load. The published author docs say so; the WIT doc comment and the repository's gadget guide do not. The `frecency` interface needs no permission: every gadget reads its own usage history (gadget API 0.11).

## State (checked 2026-11-23)

The manifest parser has the boolean opt-ins (`clipboard`, `website-metadata`, `path-resolver`, `app-icons` and `inline-view`, in `gadgets/gadget-manifest/src/permissions/mod.rs`), and the interface gate refuses a component that imports a gated interface without its permission (`is_provisioned` in `crates/torchsnap-core/src/wasm/interface_gate.rs`).

Already documented:

- torchsnap-docs (branches `next` and `gpui-rewrite`): `src/content/docs/development/manifest.mdx` lists the flags, and `interfaces/imports.mdx` says "Requires permission `clipboard = true`" and "`frecency = true`" in each section.
- The WIT's package comment (`gadgets/gadget-sdk/wit/deps/host/host.wit`) says every service is gated by the manifest except the type-only interfaces, `logging`, `platform` and `assets`.

Still missing:

1. **The WIT interface comment.** The `clipboard` comment in `gadgets/gadget-sdk/wit/deps/host/host.wit` names no gate, while `website-metadata`, `opener`, `http` and `filesystem` name theirs. The WIT feeds the SDK's rustdoc.
2. **`docs/api/gadget-development.md`**: the `[permissions]` example lists only `website-metadata` among the flags, and the `clipboard` section does not mention its gate. The guide's opening says the WIT wins where the two disagree.

## Impact

A gadget author who follows the WIT or the repository guide adds `clipboard::write_text`, ships without the flag, and the gadget fails to load with an interface-gate error.

## Suggested fix

One gate sentence in the WIT interface comment, mirroring the `website-metadata` wording, and a note that the gate applies at load time (interface gate), not per call. Add the flags to the `[permissions]` example and the clipboard section of `docs/api/gadget-development.md`, or leave the guide to the todo in Relations, which covers the same section.

## Relations

- Relates to: [Update the gadget developer docs after the provisioning refactor](01KR6K1J31B0P9J2R5PVCSHEYW-update-the-gadget-developer-docs-after-the-provisioning-refactor.md), the same `[permissions]` section of the repository guide
