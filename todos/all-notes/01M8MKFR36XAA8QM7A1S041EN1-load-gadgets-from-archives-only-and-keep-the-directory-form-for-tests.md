---
title: "Load gadgets from archives only and keep the directory form for tests"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, security]
---
# Load gadgets from archives only and keep the directory form for tests

A gadget can be loaded from a `.torchsnap` archive or from a plain directory with a `manifest.toml`. The directory form was added "to avoid re-zipping on every change" during development. It is read in every root, the user's gadgets folder included, so it has to be as safe as the archive form against links that leave the directory, and it brings a precedence rule (archive over directory of the same name) and extra steps in uninstall. If production loaded archives only, the directory reader would be a test helper without those duties.

## Finding

- `crates/torchsnap-gadget-source/src/source.rs` (about lines 229 to 390 on 2026-12-05): `DirectorySource` with `resolve_inside_root` and `existing_inside_root` (the symlink-target guard through `path_safety::existing_under_root`, whose only production user this is), `open_regular_file`, `read_directory_file` and the error mapping for files that are no regular file or not downloaded.
- `crates/torchsnap-gadget-source/src/discovery.rs`, `scan_gadget_entries` (line 107): lists archives and directories in two passes so that `foo.torchsnap` shadows `foo/`, in all three roots (System, Dev, User). The module doc calls the directories in the user root "optional directory-form gadgets for development".
- `crates/torchsnap-core/src/gadget_loader.rs` (around line 392) picks the source "by directory-ness".
- `crates/torchsnap-install/src/lib.rs` (module doc, uninstall step 2) removes "any archive installed since and the directory form".
- Two open todos are about this reader alone: `01KWFZ4KKAQ7SPWNM2NCKET1G1-directorysource-reads-residual-check-then-read-race-and-per-read-root.md` (a race between the guard and the read, and a canonicalization per read) and `01KWFZ4KKAQ7SPWNM2NCKET1FY-system-gadget-root-shadows-dev-root-in-a-debug-binary-that-has-a.md`.
- In the repository's own `gadgets/` directory (the Dev root of a debug build), every gadget has both forms, for example `gadgets/calculator/` and `gadgets/calculator.torchsnap` (eight archives on 2026-11-29). By the precedence rule the archive is the one that loads; the directory loads only for a gadget that was never packaged.
- Tests use the directory form widely: the fixture gadgets under `crates/torchsnap-gadget-runtime/tests/fixtures/` and `tests/bundled_gadget_wasm.rs` open directories.

## Why it is worth less than it costs

The case served in production: a developer who puts an unpacked gadget into a gadgets folder and wants it to load without packaging. `cargo torchsnap build` (and `just build-gadget`) writes the archive in the same step that builds the component, so the saving is zero for anyone who uses the tool. The cost is a second reader of untrusted files with its own guards, its own open bugs, a shadowing rule that already confuses which form runs, and a second thing for uninstall to delete.

## Proposal

Discovery lists `.torchsnap` files only. `gadget_loader` opens `ArchiveSource` only. Uninstall removes the archive only. `DirectorySource` moves behind the crate's `test-support` feature (or into the test helpers) as a plain reader of a trusted directory, without the symlink guard; `existing_under_root` goes if nothing else needs it. The two todos named above close.

Alternative: keep the directory form in the Dev root of debug builds only (trusted, `cfg(debug_assertions)`), and never in the System or User root. That keeps the unpacked workflow for the repository's own gadgets and still removes the untrusted case.

What would be lost: loading an unpacked gadget from the user's gadgets folder. A gadget author packs with the tool, which the developer guide tells them to do anyway.

## Effort and risk

Small to medium. `discovery.rs`, `source.rs`, `gadget_loader.rs`, the install crate's uninstall, the developer guide, and the tests that reach `DirectorySource` through the production path (they keep working through the test-support feature). `just start` must build the archives before it runs, which the staging recipes already do.

## To assess

- Does Jakob's own gadget development loop rely on a directory without an archive (a `just` recipe that builds the component but does not package)?
- `Make just start build only stale gadgets and add a gadget watch loop` (open todo): would a watch loop want the directory form back, or does it package as well?

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Effort: small to medium.
- Holds (line numbers drifted). I would take the alternative: the directory form only in the Dev root of debug builds, never in the System or User root. That removes the untrusted case and its two open todos' urgency, and keeps the repository's own unpacked gadgets loading.
- The loader fix 01M8MKZHK7 has since left the vault (no todo of that ULID exists on 2026-12-05). Check the open watch-loop todo before removing the directory reader entirely.
