---
title: "Correct outdated statements in AGENTS.md, Cargo.toml and quality.just and write down where a module's tests live"
kind: docs
component: project
origin: review
tags: [cleanup, tooling]
---
# Correct outdated statements in AGENTS.md, Cargo.toml and quality.just and write down where a module's tests live

From the cleanup review of 2026-12-26, collected from two reviewers and read in the files. Four places where the text for contributors is wrong or silent. No rule changes.

## Scope

- **`AGENTS.md`, "Releases and signing": the release files.** It says "Each release ships one arm64 DMG uploaded as `Torchsnap.dmg`" and, further down, that a release uploads the update archive, its `.sig` and `release.json` next to it. A release has seven files (ADR 0070, `docs/releasing.md`). The Linux ones are missing. Replace the bullet by:

      - A release has seven files, listed in `docs/releasing.md`,
        "Releasing": the arm64 `Torchsnap.dmg`, the Mac's update archive
        with its `.sig`, the Linux AppImage with its `.sig`, the Linux
        tarball and `release.json`. The bundle is `Torchsnap.app`,
        identifier `app.torchsnap` (ADR 0024, 0070).

- **`AGENTS.md`, "Release order".** It leaves out the step that sets the release tag in the texts for gadget authors (step 2 of `docs/releasing.md`, "Making a release"). Add "release tag for gadget authors updated" before "committed and pushed".
- **Root `Cargo.toml`, first line.** "four crates and the Markdown parser they share". The workspace has 17 crates under `crates/` and two tools. Say "The root workspace of Torchsnap: the app, its crates and two tools, with a fixed dependency direction (ADR 0033)."
- **`just/quality.just`, comment above `lint-gadgets`.** "deliberately kept items carry a targeted `#[allow(...)]`" contradicts `docs/development.md`, "Lints": an `#[expect(lint, reason = "...")]`, never an `#[allow]`. Write the second.
- **`docs/development.md`, "Testing efficiently".** The test layout is followed in the whole repository (591 files named `*_tests.rs`), and `is_test_file_name` in the architecture test relies on it, but only a comment there says so. Add:

      The tests of a module live in a file next to it, `<module>_tests.rs`,
      which the module declares with
      `#[cfg(test)] #[path = "<module>_tests.rs"] mod tests;`. A `tests.rs`
      holds the tests of a directory module. No production file has its
      tests inline. The architecture test tells test code by these names.

## Done when

The five texts are changed. `just test-tools` and `cargo test -p torchsnap-architecture` pass.

Effort: small.

## Relations

- Relates to: [Cut AGENTS.md down to rules and leave descriptions to the documents that hold them](01MAT296MM6D28119VWRJHQ6G0-cut-agents-md-down-to-rules-and-leave-descriptions-to-the-documents.md), which would drop the first two passages. If it is decided first, only the other three remain.
