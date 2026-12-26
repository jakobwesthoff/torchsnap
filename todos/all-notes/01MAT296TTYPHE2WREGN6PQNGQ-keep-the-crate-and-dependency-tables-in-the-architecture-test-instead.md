---
title: "Keep the crate and dependency tables in the architecture test instead of in three places"
kind: docs
component: project
status: needs-discussion
origin: review
tags: [cleanup, simplification]
---
# Keep the crate and dependency tables in the architecture test instead of in three places

From the cleanup review of 2026-12-26. Two reviewers found it independently. Which crate may depend on which is written in `crates/torchsnap-architecture/tests/architecture/dependencies.rs`, in ADR 0033 and in `docs/development.md`. Only the first is checked, and the ADR has fallen behind. Compared in the files, nothing run.

## Changes a decision

ADR 0033 (Build the UI in GPUI and split the host into crates with a fixed layering), sections "Crates" and "Layering and bans", and one sentence of ADR 0009.

- **What it wanted.** A reviewed statement of the layers, which the test then holds.
- **What it costs today.** A new crate is entered in the ADR too, or gets an ADR of its own: the decision of ADR 0074 ends in one new row for ADR 0033's tables. The copy in ADR 0033 is wrong in several places:
  - It says "The order from the bottom is `base`". The bottom is `torchsnap-gadget-manifest`, which `torchsnap-base` depends on (`CORE_FAMILY_LAYERS`).
  - It bans `tauri*` in nearly every row. The test has no such ban, and Tauri is gone.
  - It exempts `torchsnap-gadget-runtime`, `torchsnap-builtin-gadgets` and `torchsnap-gadget-host` from the ban on `objc2*`, as do the test and the guide. None of the three names `objc2` in its manifest any more.
- **Why change it.** The decision is the direction. The rows are its present state.
- **What would be lost.** An edit of the test's table then changes the edges inside the host logic without a decision record. The borders that matter stay in the ADR.
- **The amending ADR would say:**

  > `torchsnap-app` is the only crate that sees the host logic, the platform and the UI together. The host logic and `torchsnap-platform` do not depend on each other, and neither depends on GPUI. `torchsnap-ui` knows nothing of the host logic. The crates a gadget compiles in, or that check a gadget, know nothing of the host. The host logic is layered, from the bottom: base, storage, gadget services, the gadget runtime and the built-in gadgets, the gadget host. Below it are the rule crates in `gadgets/` that the host shares with the SDK. Only `torchsnap-platform` and `torchsnap-clipboard` link `objc2` themselves.
  >
  > `CRATE_RULES` and `CORE_FAMILY_LAYERS` in the architecture test are the full table. A new crate or a new edge inside the host logic is an edit there and needs no ADR. An ADR is needed to change one of the borders named here. What a crate holds is written in its README.

- **ADR 0009** says of `torchsnap-gadget-manifest`: "Core re-exports it under its old module paths and keeps what only the host does with a manifest". The new sentence: "The host logic imports it by its own name. `torchsnap-base` re-exports the settings page model, the path variables and the error chain, which every crate uses through it. Core keeps what only the host does with a manifest".

## Work

- Write the ADR. In ADR 0033, replace the crate list, the crate table and the dependency table by a line that points to it. The paragraphs on service traits and on `test-support` stay.
- `dependencies.rs`: give the three crates `direct_bans: CORE_FAMILY_DIRECT_BANS`. That should pass at once. The comment "Table 4.1 of the architecture" names a document nobody has; drop it.
- `docs/development.md`, "The architecture rules": keep the prose on the layers and the picture, and link to the test in place of the table.

## To decide

1. As above. I recommend it: about 100 lines less in the ADR, and an edge is edited in one place.
2. Correct the ADR's tables and keep them. They will lag again, as nothing checks them.

Best argument against it: a table in prose is easier to read than Rust constants. `docs/development/crates.svg`, which is drawn from `cargo metadata`, covers most of that.

Effort: small.

## Relations

- Relates to: [Let the architecture test refuse host logic in the platform crate and a crate nobody entered](01MAT2969WFQ38KQ0GPX0A64F9-let-the-architecture-test-refuse-host-logic-in-the-platform-crate-and-a.md), which closes the gaps in the table and needs no decision
- Relates to: [Import manifest and contract types from the crates that define them and remove the re-exports left from the one-crate time](01MAT2900A3B1E66CZ7DW6KK7B-import-manifest-and-contract-types-from-the-crates-that-define-them-and.md), which needs the new sentence of ADR 0009
- Relates to: [Move the welcome state out of the updater crate](01MAT295QMZV0X48Y1YF6T2Z6Y-move-the-welcome-state-out-of-the-updater-crate.md), which changes a row of the crate table and needs no change of ADR 0033 once the table is gone
- Relates to: [Check the dependency rules for the Linux target as well](01M9X6EC5F8HXA3JYJWR1X2RNG-check-the-dependency-rules-for-the-linux-target-as-well.md)
