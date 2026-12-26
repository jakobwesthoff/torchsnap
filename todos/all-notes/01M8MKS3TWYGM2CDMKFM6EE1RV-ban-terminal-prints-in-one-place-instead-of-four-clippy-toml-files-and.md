---
title: "Ban terminal prints in one place instead of four clippy.toml files and an architecture rule"
kind: refactor
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, simplification]
---
# Ban terminal prints in one place instead of four clippy.toml files and an architecture rule

The rule "output goes through the `log` crate, no `println!`, `eprintln!` or `dbg!`" is enforced twice. Clippy's `disallowed-macros` bans the three macros in `torchsnap-app`, `torchsnap-ui`, `torchsnap-platform` and `torchsnap-clipboard`. The architecture test `bans::no_source_prints_to_a_terminal` bans five macros by name in the `src/` of every crate of its list, these crates included. One mechanism is enough.

## Finding

- `crates/torchsnap-app/clippy.toml`, `crates/torchsnap-ui/clippy.toml`, `crates/torchsnap-platform/clippy.toml`, `crates/torchsnap-clipboard/clippy.toml`: `disallowed-macros = [std::println, std::eprintln, std::dbg]`, each with the reason "log through the `log` crate (ADR 0033, D19)". Clippy resolves the macro path, so a renamed import cannot hide it, and it lints all targets of these crates under `lint-workspace-clippy --all-targets`.
- `crates/torchsnap-architecture/tests/architecture/bans.rs`: `TerminalPrints` (line 136) matches the last path segment against `["eprintln", "println", "eprint", "print", "dbg"]`, inside macro bodies too, and `no_source_prints_to_a_terminal` (line 200) runs it over `src/` of `source_crate_dirs()` (the `CRATES` list of `workspace.rs` plus `gadgets/gadget-sql` and `gadgets/gadget-manifest`), with `PRE_LOGGER_PATHS` (`src/single_instance.rs`) as the one exemption. Its comment gives the reason it exists beside clippy: "This rule covers `src/` of the other crates as well, where a build script or an example may print and clippy cannot tell the two apart." 0.195 s per run in the gate log of 2026-11-29 20:04, and the planted test `terminal_prints_are_found_but_comments_and_names_are_not`.

## Why it is worth less than it costs

The case the second mechanism serves: a crate without the `clippy.toml` entry, where a build script or an example may print. Clippy can tell them apart: lints apply per target, and a build script or example that prints takes one `#![allow(clippy::print_stdout, clippy::print_stderr)]` at its top. The cost is two lists of macros that already differ (the architecture rule has `print` and `eprint`, clippy does not), two exemption mechanisms (`PRE_LOGGER_PATHS` and `#[expect]`), and a syn walker with its planted test that a reader must learn next to clippy.

## Proposal

Use clippy's own lints, `print_stdout`, `print_stderr` and `dbg_macro`, in a `[workspace.lints.clippy]` table that every member inherits (`[lints] workspace = true`), with `allow-print-in-tests`/`allow-dbg-in-tests` in a root `clippy.toml` if tests may print. Build scripts and examples that print carry an `allow` at their top, `single_instance.rs` an `#[expect]` with its reason. Then delete `TerminalPrints`, `no_source_prints_to_a_terminal`, `PRE_LOGGER_PATHS` and the planted test, and the four `disallowed-macros` entries.

Alternative: keep the architecture rule and drop the four `clippy.toml` entries. Less change, but it keeps a name match where clippy resolves paths.

What would be lost: the rule over `gadgets/gadget-sql` and `gadgets/gadget-manifest`, which are members of the gadget workspace, not the root one; their `Cargo.toml` would need the same lint table, since the gadget workspace's clippy runs separately.

The five own tables (app, ui, platform, clipboard, markdown) exist for one lint, `unwrap_used` (checked on 2026-12-26). Cargo lets a crate inherit the workspace table or write its own, not both, so each repeats the whole table, and the copies differ: platform and clipboard lack `return_self_not_must_use`. Put `unwrap_used = "deny"` into the workspace table as well and give all five `[lints] workspace = true`. A search found no `.unwrap()` in production code of any crate under `crates/`. The other crates use it in tests, so a root `clippy.toml` needs `allow-unwrap-in-tests = true`. The five have eight in tests today and could keep the ban by leaving the key out of their own `clippy.toml`; markdown has none and would take the root one. Test helpers outside a `cfg(test)` module need `expect()`. To confirm with one run: that clippy finds the root file for crates without their own, and what it means for the `gadgets/` workspace below the same root.

The reasons in the four `clippy.toml` files cite "ADR 0033, D19". ADR 0033 has no D19. The entries go with this todo; whatever stays should drop it.

## Changes a rule

`docs/development.md`, "Lints", says "`unwrap_used` is denied in platform, clipboard, markdown, ui and app. Use `expect()` with the reason it cannot fail." New text: "`unwrap_used` is denied in the production code of every crate. Use `expect()` with the reason it cannot fail." Nothing is lost, as no production code uses it.

## Effort and risk

Small to medium: a lint table in two workspace manifests, `[lints] workspace = true` in each member (some already have `[lints]` sections of their own to merge), allows in the build scripts and examples that print, then the deletions. `just lint` shows every site at once.

## To assess

- Do the crates' existing `[lints]` sections allow moving to inherited workspace lints, or does each keep its own table with the three lints added?
- Should tests be allowed to print? The architecture rule only scans `src/`, and `src/*_tests.rs` files are in `src/`, so tests are banned today.

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do with workspace lints. Effort: small to medium.
- Holds. Details from the check: the root `Cargo.toml` already has `[workspace.lints.clippy]`; app, ui, platform, clipboard and markdown have their own `[lints.clippy]` tables to merge; the gadget workspace needs its own table for gadget-sql and gadget-manifest. The walker only scans `src/`, so its build-script reason never applied.
