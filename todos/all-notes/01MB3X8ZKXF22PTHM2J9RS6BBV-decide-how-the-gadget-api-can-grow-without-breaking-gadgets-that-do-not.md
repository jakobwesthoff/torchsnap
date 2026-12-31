---
title: "Decide how the gadget API can grow without breaking gadgets that do not use the change"
kind: investigation
component: gadget-sdk
status: needs-discussion
origin: discussion
tags: [api-design, capabilities]
---
# Decide how the gadget API can grow without breaking gadgets that do not use the change

Any change of the gadget API stops every gadget built before it, also those that never touch the changed part. Jakob raised this on 2026-12-30 while the clipboard history was being moved to a WASM gadget: a new clipboard format should not mean that an old gadget which never uses the clipboard stops working. The clipboard is only an example. The question is about the API as a whole: whether it can be split up, or built differently, so that a gadget breaks only when something it uses changes. The options below are starting points for that discussion, none is decided.

## Why a small change breaks everything today

Several rules cause it, and removing one leaves the others (read in the code and in ADR 26, 2026-12-30):

- **The version check looks at the whole API.** `judge` in `gadgets/gadget-manifest/src/api.rs` compares the `api` of the manifest with the host's version by plain equality. It does not look at what the gadget imports.
- **All interfaces share a version.** `torchsnap:host` holds every host service, and its version is part of the name of each interface. A bump for the clipboard therefore renames `logging` and `settings` too, and an old component finds none of them. `torchsnap:gadget` moves along in lockstep.
- **Closed types cannot grow.** wasmtime compares the types of an interface exactly. A new case in an enum or a variant, or a new field in a record, makes a component built before it fail to load, even within one version (ADR 26).

ADR 26 plans the way out with version 1.0: from then on only additions are allowed, and what grows is an open type, such as an `extension` case, a `props` list or JSON for the UI tree. That promise freezes the shape the types have at that moment. So this question should be settled before 1.0. It also leaves open what happens to old gadgets when a closed type has to change after all.

## Options to discuss

- **Version each service on its own.** One package per service, such as `torchsnap:clipboard`, or versions per interface. A change then concerns only gadgets that import the service. The interfaces every gadget uses, such as `ui`, `query` and `gadget-events`, still concern everyone.
- **Judge a gadget by what it imports.** The host compares the versions of the component's imports instead of one number in the manifest. ADR 26 decided against reading versions out of import names, so this would amend it. It only helps together with separate versions.
- **Keep older versions of an interface in the host.** The host offers the old and the new version side by side and translates the old one. This carries old gadgets over a real break, and costs code and tests for every version that is kept.
- **Make types open where growth is likely.** A clipboard format as a name instead of an enum, for example, with unknown names refused or skipped by a clear rule. This gives up the compiler's check in the WIT. The SDK can keep it for authors with an enum that has a case for unknown values.

## Worth looking at first

- Which changes from 0.16 to 0.19 broke gadgets, and which of the options would have prevented each. That shows what is worth its cost.
- The clipboard interfaces of 0.19 (`clip-format`, `clip-item`), planned as closed types on 2026-12-30.
- How other plugin systems on the component model version their interfaces, and what wasmtime offers for matching versions.

## Done when

- The direction is discussed with Jakob and recorded in an ADR that amends ADR 26.
- The work that follows from it has todos of its own, and the 1.0 todo below reflects it.

## Relations

- Relates to: [Make both gadget packages 1.0.0 with the additive-only promise](01M7V7V4PMH270VXMTR8972F2S-make-both-gadget-packages-1-0-0-with-the-additive-only-promise.md)
- Relates to: [Judge an update across an API bump against the installed manifest's permissions and migrations](01M84KWZ2E4G7HBJT5HH5M1QRS-judge-an-update-across-an-api-bump-against-the-installed-manifests.md)
