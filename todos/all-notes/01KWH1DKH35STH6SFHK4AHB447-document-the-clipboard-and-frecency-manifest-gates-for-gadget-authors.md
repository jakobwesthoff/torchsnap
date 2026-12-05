---
title: "Document the clipboard and frecency manifest gates for gadget authors"
kind: docs
component: gadget-sdk
---
# Document the clipboard and frecency manifest gates for gadget authors

A gadget that imports the `clipboard` or `frecency` interface needs `clipboard = true` or `frecency = true` under `[permissions]` in its manifest, or it fails to load. The published author docs say so; the WIT doc comments and the repository's gadget guide do not.

## State (checked 2026-11-20)

The manifest parser has the boolean opt-ins (`clipboard`, `frecency`, also `settings`, `sql-storage` and `path-resolver`, in `crates/torchsnap-core/src/wasm/manifest/permissions/mod.rs`), and the interface gate refuses a component that imports a gated interface without its permission (`is_provisioned` in `crates/torchsnap-core/src/wasm/interface_gate.rs`).

Already documented:

- torchsnap-docs (branches `next` and `gpui-rewrite`): `src/content/docs/development/manifest.mdx` lists the flags, and `interfaces/imports.mdx` says "Requires permission `clipboard = true`" and "`frecency = true`" in each section.
- The WIT's package comment (`gadgets/gadget-sdk/wit/deps/host/host.wit`) says every service is gated by the manifest except the type-only interfaces, `logging`, `platform` and `assets`.

Still missing:

1. **The WIT interface comments.** The `clipboard` and `frecency` comments in `gadgets/gadget-sdk/wit/deps/host/host.wit` name no gate, while `website-metadata`, `opener`, `http` and `filesystem` name theirs. The WIT feeds the SDK's rustdoc.
2. **`docs/api/gadget-development.md`**: the `[permissions]` example lists only `website-metadata` among the flags, and the `clipboard` and `frecency` sections do not mention their gate. The guide's opening says the WIT wins where the two disagree.

## Impact

A gadget author who follows the WIT or the repository guide adds `clipboard::write_text` or `frecency::top_items`, ships without the flag, and the gadget fails to load with an interface-gate error.

## Suggested fix

One gate sentence in each of the two WIT interface comments, mirroring the `website-metadata` wording, and a note that the gate applies at load time (interface gate), not per call. Add the flags to the `[permissions]` example and the two sections of `docs/api/gadget-development.md`, or leave the guide to the todo in Relations, which covers the same section.

## Relations

- Relates to: [Update the gadget developer docs after the provisioning refactor](01KR6K1J31B0P9J2R5PVCSHEYW-update-the-gadget-developer-docs-after-the-provisioning-refactor.md), the same `[permissions]` section of the repository guide
