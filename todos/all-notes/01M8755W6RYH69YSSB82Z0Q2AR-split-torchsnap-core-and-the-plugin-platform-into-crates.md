---
title: "Split torchsnap-core and the plugin platform into crates"
kind: investigation
component: gadget-host
origin: discussion
tags: [gpui-rewrite, migration, performance]
---
# Split torchsnap-core and the plugin platform into crates

torchsnap-core is one crate of 159 000 lines (39 432 production, about
99 000 test, 2026-11-24). Every change rebuilds all of it, including every
mutant of a mutation run, and its tests cannot run apart. Jakob agrees to
split it, and the plugin platform in particular, for structure, separate
tests and build speed. First proposal (lead, to check in the review):
wasm host runtime, storage and SQL, capabilities, install and catalog,
updates, console. Also look for repeated structures in the platform (for
example the per-capability start, take and error code of command, HTTP
and website metadata). Result: a crate map with dependencies and the
order of the moves.

## Findings (architecture review, 2026-11-24)

- The 19-module cycle (28 331 lines) is a layering accident: against a sensible level order only 9 production edges point upward, each fixable by moving 20 to 1 100 lines (details in the report).
- Recommended map: base, console, storage, settings, gadget-source, host-api (commands, views, host, Gadget contract, frecency, status notes), images, network, caps, wasm, builtin-gadgets, gadget-host, install, updates, control; `torchsnap-core` stays as facade and composition root. 14 new crates, or 9 with merges.
- Heavy dependencies: wasmtime and zip only in wasm (about 12 000 lines, a third of the crate with tests); rusqlite in storage; tar, minisign, flate2 only in updates; clipboard-rs and objc2 in builtin-gadgets.
- Order: (0) the 9 cuts inside the crate, one commit each, worth doing alone; (1) leaves nothing uses: updates, control, install; (2) base, console, storage, settings; (3) host-api, images, network; (4) gadget-source, caps; (5) wasm, builtin-gadgets, gadget-host. `pub use` re-exports in core keep paths stable.
- Gain, from the graph: a wasm edit rebuilds only wasm, gadget-host, core and app; wasm tests (about 34 % of all lines) run alone. Edits in base, console, storage, settings and host-api still rebuild nearly everything above. No timings, nothing built.
- Effort: cuts M in total, each crate move S to M, wasm L; guards (`architecture.rs`, just recipes, ADR 0073) M.
- Risks: about 35 named `pub(crate)` items become public; shared test helpers (`log_capture`, `ReadOnlyDir`, `RecordingHost`, `views::native::tests`) need a dev crate or features; about 11 caps tests move to wasm; `wasm/manifest/conversions.rs` must move to caps (orphan rule); 58 `record!` sites.
- Open: crate count (I recommend 14); app imports leaf crates directly (I recommend yes, 116 sites); fold `core::platform` into `torchsnap-platform` later (I recommend a separate todo).

Full report: [Core crates review 2026-11-24](_assets/01M8755W6RYH69YSSB82Z0Q2AR-split-torchsnap-core-and-the-plugin-platform-into-crates/core-crates-review-2026-11-24.md)

## Decisions

- 2026-11-24, Jakob: for now only the nine cuts inside torchsnap-core that dissolve the module cycle; the crate count is decided later. He asked whether `wasm` should be named after gadgets and what `gadget_host` is; naming is open (asqr 01M8797GMDR7XCYRGBMVE8P741).
- 2026-11-24, lead: the app will import updates, control and install from their own crates; folding `core::platform` into torchsnap-platform becomes its own todo when the split starts.
- 2026-11-24, Jakob: `wasm` becomes `gadget-runtime` (the runtime for WASM gadgets: loading, manifest, wasmtime, host API) and `gadget_host` stays `gadget-host` (registration, lifecycle, settings dispatch, shortcuts, search routing and actions of all gadgets).
- 2026-11-24, Jakob: the full split follows right after the nine cuts, bottom-up, each step its own green commit; fine granularity (about 14 crates, merged only where two parts always change together); crate names `torchsnap-<module>`, new names `torchsnap-base`, `torchsnap-host-api`, `torchsnap-images`, `torchsnap-gadget-source`; the lead decides details and may go without asking.
- 2026-11-24, Jakob: moving the macOS code of core::platform into torchsnap-platform is done together with the split (its own todo).
- 2026-11-24, Jakob: every crate gets a short `README.md` in its directory: what the crate is for, roughly how it works, where to start using it, with short code snippets, written as a short step-by-step developer how-to that reads well. New crates get theirs in the commit that creates them.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
