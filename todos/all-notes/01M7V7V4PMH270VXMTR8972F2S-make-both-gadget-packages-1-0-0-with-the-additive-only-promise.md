---
title: "Make both gadget packages 1.0.0 with the additive-only promise"
kind: feature
component: gadget-sdk
status: blocked
origin: discussion
tags: [gpui-rewrite, api-design, security, migration, testing]
---
# Make both gadget packages 1.0.0 with the additive-only promise

Step U7 of the gadget UI and API plan.

Until this step `torchsnap:host` and `torchsnap:gadget` stay at 0.x minors, each of which breaks built gadgets and is rebuilt in lockstep with the bundled gadgets. This step makes both packages 1.0.0, the first compatibility promise: within a major only additions are made (new interfaces, new functions in imported interfaces, new types, new names in the vocabulary, new `extension` kinds), so a gadget built for 1.0 runs on every 1.x host without a translation layer. It also adds the hostile-gadget test fixture and the author documentation that third-party gadgets with their own UI need. The design is `plans/gadget-ui2/architecture.md` in the GPUI rewrite logbook (sections 9.12, 10.2, 10.4, 10.5, 14.2 "U7"). It depends on every step above it; the chain is U6, U5, U4, R6 and through R6 everything before.

## Scope

**Precondition, met:** a working time limit for guest calls. U0 showed that an epoch deadline bounds guest time under Winch, and step U2 built it (`3c506adb`, ADR 0118).

**Versions and the refusal rule** (10.2, 10.4):

- Both packages 1.0.0. Until now ADR 0093's check is the exact track (wasmtime matches a `0.5.x` import only to `0.5.x`; both packages are at 0.5.0 from R3, `HOST_GADGET_API` in `crates/torchsnap-core/src/wasm/manifest/api.rs`); from 1.x it becomes "same major and gadget minor at most host minor", with the same user-facing wording.
- `HOST_GADGET_API` becomes a table of supported (package, major, max minor); `from_linker_error` reads the package from the failing name; a gadget that imports a newer `torchsnap:host` minor fails to link on an older host and is reported as "needs a newer Torchsnap". `api` is the major.minor of `torchsnap:gadget`, and a test asserts it moves with either package. `level` is a second number with the same wording; the stamp tool writes `api` always and `level` only when absent.
- An ADR amending ADR 0056 and ADR 0093 records the additive rule.

**The compatibility check** (10.5): a test compares the WIT with a copy of the last released WIT kept beside it (proposed `wit/released/` in `gadgets/gadget-sdk/`) through `wit-parser` and fails when an interface, function, type, field, case or name of the released major changed or vanished. Additions pass. A release copies the WIT into that directory.

**Closed error variants** (10.5): each closed capability error variant of the services (`clipboard-error`, `opener-error`, `http-error`, `fs-error` and the rest) gets an `other(string)` case or is confirmed final before the promise. `http-method`, `platform.os` and `platform.arch` already end in `other(string)`. The types that stay closed are those that never grow: the property `value` kinds, `logging.level`, `sql-value`.

**Hostile-gadget fixture** (9.12):

- The `hostile-ui-gadget` fixture beside `crates/torchsnap-core/tests/fixtures/trapping-calls-gadget`, returning a cycle, two parents, trees over every cap, bidi text, duplicate keys, a refresh storm, a swap 50 ms before Enter, a loop and `http` inside `update`, with its tests.

**Author documentation** (Q34): no credentials in gadget UI (a secret is a `secret` setting, drawn and stored by the host); the vocabulary levels as a public compatibility table.

Not part of this step: the translation of older gadgets after a break (decided when a break is due, Q33), probing the world from the component's exports and `api` as a range (with the first 1.x minor), `supports(feature)`, kind-string interning, `normalize(tree, level)`, WASI 0.3 (10.2, "Later").

## Breaks

No build outside the repository breaks, since none exists before this step; from here on builds outside the repository exist and the additive rule protects them. Both packages go to 1.0.0, so gadgets built against 0.x stop loading until rebuilt; the bundled gadgets, the workspace gadgets and the fixtures are rebuilt in lockstep, as at every 0.x minor, which Q31 accepted (section 14.2).

## Decisions

- 2026-11-20, maintainer: no gadgets from outside the repository need to keep running; one break at U1 and 0.x minors rebuilt in lockstep until this step (Q31, L3).
- 2026-11-20, maintainer: within a major only additions, and older gadgets run without a translation layer; translation after a break is decided when one is due; adding a case to a WIT list breaks, so what grows is open by design (Q33).
- 2026-11-20, maintainer: the vocabulary levels are a public compatibility table in the gadget docs (Q34).
- 2026-11-20, maintainer: consent for privileged services is a manifest permission in the install review, for everyone, when native gadgets move (Q35; not built here).
- 2026-11-20, Jakob: if U0 shows that neither an epoch deadline nor wasm fuel bounds guest time under Winch, a working time limit is a precondition of this step, so our own views ship without a gadget being able to hang a call.
- 2026-11-20, maintainer: no gadget chip and no marker for gadgets from outside the bundle (Q21, Q41); the label question is its own todo.

## Open questions

- For each closed capability error variant: does it get an `other(string)` case or is it final? The architecture asks for one of the two for every variant before the promise and decides none.
- Values the architecture marks as first values and to be tuned against the bundled gadgets before the promise (17.4): the caps of 9.2, the 48 MiB hostcall fuel, the 16 MiB `filesystem` read cap, the 2 s `search` skip, the 4 view levels, the inline score range.
- Section 17.2 lists checks that remain unverified and matter for the promise: the licences of `unicode-segmentation`, a confusables crate and `comrak`; the WIT of section 13 was parsed only in an earlier form and in parts.

## Done when

- Both packages are 1.0.0; the WIT compatibility test passes against `wit/released/`, and a deliberate change of a released type makes it fail.
- Tests cover: a 1.0 gadget on a 1.1 host runs; a gadget that imports a newer `torchsnap:host` minor fails to link on an older host with "needs a newer Torchsnap"; `api` moves with either package.
- The `hostile-ui-gadget` fixture never crashes the host or blocks disable and quit.
- The author documentation in torchsnap-docs `next` carries the levels table and the credentials rule.
- `just fullcycle` green; `CHANGELOG.md` entry under `[Unreleased]`.

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
- Depends on: [Let launcher views run async tasks owned by their session](01M7V7T5YE2ZN2QP09TPMVEACC-let-launcher-views-run-async-tasks-owned-by-their-session.md)
- Depends on: [Add large collections, the grid and the detail pane to launcher views](01M7V7S7GEAMJ0HYW73H71H8DN-add-large-collections-the-grid-and-the-detail-pane-to-launcher-views.md)
