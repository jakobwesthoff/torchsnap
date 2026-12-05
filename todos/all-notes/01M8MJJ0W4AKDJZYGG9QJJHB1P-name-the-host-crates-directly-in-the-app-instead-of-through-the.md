---
title: "Name the host crates directly in the app instead of through the torchsnap-core re-exports"
kind: refactor
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, api-design]
---
# Name the host crates directly in the app instead of through the torchsnap-core re-exports

`torchsnap-core` re-exports 31 modules of 12 other crates under the paths they had before the core split, and the app names nearly all host code through those paths. The split is finished and nothing outside the workspace builds on the paths, so the re-exports are a compatibility layer for our own code. They also hide which crate a type lives in, which is the problem Jakob named on 2026-11-27 ("he no longer knows what lives in which crate").

## Finding

`crates/torchsnap-core/src/lib.rs:20-36` holds ten `pub use` lines. Some rename on the way: `torchsnap_gadget_runtime` becomes `wasm`, `torchsnap_builtin_gadgets` becomes `gadgets`, `torchsnap_builtin_gadgets::platform` becomes `platform`, `torchsnap_console::record` appears a second time as `record`. The crate doc says why: "so `torchsnap_app` keeps naming them through `torchsnap_core`". ADR 33 records it as "re-exports the modules of the crates below under their former paths".

Counted on 2026-11-29 with `rg -o 'torchsnap_core::\w+'` over `crates/`: 591 paths (668 on 2026-12-05), the largest groups `error` 84, `best_effort` 73, `gadgets` 70, `settings` 67, `console` 51, `commands` 33, `gadget_host` 27. The app's `Cargo.toml` already depends directly on `torchsnap-console`, `-control`, `-install`, `-updates`, `-markdown` and `-platform`, and five app files import `torchsnap_console` and friends directly, so both spellings exist side by side.

What `torchsnap-core` owns itself is small: `gadget_loader.rs` (539 lines on 2026-12-05) and `mascot/` (about 1 000 lines with data), plus the API compatibility tests.

## Why it is worth less than it costs

The re-exports served the split while it ran: code could move crate by crate without touching the app. That migration is done. What stays is a second name for every host module, three of them different from the crate name (`wasm`, `gadgets`, `platform`), and a reader of the app who cannot tell from an import which crate to open. `torchsnap_core::platform` is the built-in gadgets' trait module, while `torchsnap_platform` is a different crate, which is easy to mix up.

The cost in lines is tiny (17 lines). The cost is in orientation, and in a build edge: every app file that needs `torchsnap_base::error` reaches it through a crate that links wasmtime.

## Proposal

Replace `torchsnap_core::<module>` in the app by the owning crate's path (`torchsnap_base::error`, `torchsnap_settings`, `torchsnap_gadget_host`, ...), add the direct dependencies to `crates/torchsnap-app/Cargo.toml`, and delete the `pub use` lines. `torchsnap-core` keeps `gadget_loader` and `mascot`, and its name could then say that (a later question for the crate-count todo).

Alternative: keep the facade but make it the only way (remove the app's direct dependencies on console, control, install, updates). That gives one spelling too, at the price of a crate whose content is other crates.

What breaks: nothing at run time. The architecture tests name `torchsnap_core` paths in `imports.rs` and `product_words.rs` and the dependency allowlists in `dependencies.rs`; they need the new paths. ADR 33 gets an amendment.

## Effort and risk

Medium, mechanical: about 590 path edits that a script can do, plus the architecture rules. No behaviour change. Check `just check`, the architecture crate, and that the app's module rules (which module may name which) still express what they meant when they are written against crate names.

## To assess

- Does the app's import rule set get simpler or harder when it names crates instead of `torchsnap_core::<module>`?
- Should this wait for the answer of the crate-count investigation, which may merge crates and change the names again?
- Is there any value left in a single crate that the headless example (`crates/torchsnap-core/examples/headless.rs`) can use as its only dependency?

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Holds (14 `pub use` statements in 17 lines; the app already names the host crates directly in far more than five files: platform 78, updates 30, install 19 and more against 145 that use `torchsnap_core`).
- Do after the crate-count investigation `01M8E9EFW9` decides which crates stay, and after the naming plan's steps that edit the same paths (N8 above all), so the 590 edits are made once.

## Relations

- Relates to: [Find out whether the workspace has too many crates, and draw how they fit together](01M8E9EFW954WCE1TR7R8MKENV-find-out-whether-the-workspace-has-too-many-crates-and-draw-how-they.md)

Found by Fable in the review of 2026-11-29 (simplification).
