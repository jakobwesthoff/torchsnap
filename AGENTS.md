# Torchsnap: project rules

## Workflow

- Every change is checked against the documentation: `docs/`, the crate
  READMEs, this file, `README.md`, torchsnap-docs and, less often,
  torchsnap-web. What needs a change is changed and committed in the same
  piece of work. State the result, also when nothing needs a change.
- Every document you write or change follows
  `docs/documentation-writing-howto.md` of torchsnap-docs, the docs in this
  repository included: say what a thing is before what limits it, explain
  a term at its first use, and leave out history and lists or counts that
  grow. Its parts on callout components, links and screenshots hold for
  the docs site only.
- Run `just fullcycle` before code changes land on `main`. On a work
  branch, a commit whose change stays inside one or a few crates and
  changes no behaviour elsewhere may run only `just fmt-check` plus
  clippy and the tests of the crates it touches. The full run comes at
  least once before the branch lands, and after any step that touches
  many crates, `Cargo.lock`, a visual reference or shared test support.
- While you work, build and test only the crates you change
  (`just test-unit <crate>`), not the crates above them. `torchsnap-app`
  lies above nearly every other crate, and its tests take minutes to
  build. Run them when you change that crate, and once before the branch
  lands.
- Run `just test-tools` only when a change touches `tools/`, `just/`,
  `Justfile`, `packaging/`, the CI workflow, a `Cargo.toml` or a lock file, or
  adds or removes a crate. `just fullcycle` does not contain it.
- Every user-visible change gets a `CHANGELOG.md` entry under
  `[Unreleased]` (Keep a Changelog: `Added`, `Changed`, `Removed`,
  `Fixed`).

## Tests and quality gates

- Work that starts from `main` needs no full run before the first
  change, as every code change there has passed `just fullcycle`. Run
  it once first when you start from a branch whose last full run you
  don't know, or on a machine or toolchain that has not built this
  repository before. If it fails, tell the user what fails and propose
  fixing it before starting the other work.
- When a test fails that your change should not touch, run that test on
  the commit you started from before you look for the cause.
- Every piece of code you touch gets thorough test coverage, edited code
  as much as new code. Cover the behavior of each changed path,
  including its error and edge cases, not just the happy path.
  A test double (a fake of the operating system, a mock of a port) gets
  tests only for the rules it takes over from the real code, such as a
  hotkey pause or a mount match. It gets none for recording a call or
  returning what a test chose, as the tests that use it cover that.
- Work test-first. For a bug, write a regression test that reproduces
  it, run it and see it fail, then fix the code until it passes.
- Keep every quality gate green on `main`: `just fmt-check`,
  `just lint`, `just test`. Clippy runs with
  `-D warnings`, so a clippy warning is a failure. Fix it rather than
  silencing it with `#[allow]`.
- The crates of the root workspace keep their direction (ADR 0033, 0086):
  `crates/torchsnap-architecture/` checks which crate may
  depend on which and which modules of the app may name which.
- `mod.rs` and the `lib.rs` of a library crate hold docs, `mod` and `use`
  lines and what several files of the folder share. Code that does the
  work of the module gets a file with a telling name.
  `docs/development.md`, "What belongs in `mod.rs`", has the details.
- `docs/development.md` lists the lints, the environment variables, how
  to add a dependency or a runtime file, the platform and bridge
  patterns, the visual and control tests and the accessibility rules.

## Todos

- `todos/` is an ntropy vault; its `README.md` lists the components and
  tags. File, update and close todos through the `ntropy-todos` skill,
  never by writing files into `todos/all-notes/` by hand. Code comments
  and docs cite a todo by its current filename without a path
  (`<ULID>-<slug>.md`); a retitle renames the file, so update those
  citations with it.
- Once a todo is implemented, delete it and deal with every reference
  to it (find them with
  `rg -i <ulid> . ../torchsnap-docs ../torchsnap-web`). If a
  referencing file needs information from the todo, copy just that part
  into it, compact and precise.
- After a large work package is done, have Sonnet or Haiku agents
  (choose per scan) check all todos for work that is already done.
  Delete todos that are fully done and rewrite partly done ones so they
  cover only the remaining work.
- A todo cites a branch only if it is on GitHub, where every reader of
  the repository can reach it. Prototype code a todo needs goes into
  the todo as an asset (patch files added with `ntropy asset add`),
  unless a branch on GitHub is worth keeping for it.

## References

Somebody who has only this repository must be able to follow everything
written in it. This holds for comments, test names, docs, ADRs, todos with
their assets, and commit messages.

- Name only what a reader can look up: the code, ADRs and todos of this
  repository, its public sister repositories and public sources.
- Leave out how the work went: labels of a plan or a review, rounds of
  questions, and the person or agent something came from. State a decision
  with its reason, and its date where that helps.
- Leave out private repositories and servers, paths of one machine, and
  notes or logs that are not in the repository.
- A comment says what the code does now and why, not what it did before.
  What older releases left on a user's disk is a reason that still holds.
  Name the releases.

| Bad | Good |
|---|---|
| `held back (R3's dwell)` | `held back (the dwell, ADR 5)` |
| `The ratios pin the decision (asqr round 144)` | `The ratios are pinned, so a palette change shows here` |
| `Jakob, round 131: not now, keep it for later` | `Decided: not now, as no gadget needs it yet` |
| `Found by a reviewer: the file is read twice` | `The file is read twice` |
| `As measured (vm-logs/xfce/watch.log:136)` | `As measured on Xfce` |
| `The old check cut the url at the first )` | `A check that cuts the url at the first ) misses the mask` |
| `Ported from useSearch.ts of the React launcher` | nothing, as the code says what it does |
| `The Tauri build named the file this way` | `Releases up to 0.16 named the file this way` |
| `/home/jakob/vms` | `$TORCHSNAP_VM_DIR` |

## License headers

Every source file starts with the MPL-2.0 header, after a shebang line if
there is one. Add it to any source file that lacks it.

Rust:
```
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
```

Shell and Python scripts, `Justfile`, `.just`:
```
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.
```

SQL:
```
-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.
```

WIT: same text with `///` prefix.

No header: `.json`, `.toml`, `.lock`, `.md`, images, other non-source
config.

## Gadgets

- Every gadget we release is a WASM component. We ship no native gadget, which
  is one whose code is compiled into the app. When a gadget needs something the
  gadget API cannot do yet, extend the API (ADR 0128).
- Build with plain `cargo build --release` in `gadgets/`;
  `gadgets/.cargo/config.toml` sets the default target `wasm32-wasip2`.
  `cargo-component` is not used; do not add it or recipes that need it.
- `wit_bindgen::generate!` lives in `gadgets/gadget-sdk/`. Gadgets use
  `use torchsnap_gadget_sdk::prelude::*;` and `define_gadget!(MyGadget)`.
- Only ids listed in `gadgets/bundled.toml` ship in the app. Unlisted
  gadgets under `gadgets/<id>/` still load in debug builds (ADR 0018).
- SQLite files use the `.sqlite3` extension (ADR 0010).
- A gadget has no `frontend/` folder and no TypeScript SDK. The
  `[frontend]` tables of a manifest are ignored (ADR 0035).

## Generated assets

- The mascot set is drawn and exported outside this repository. Never edit
  `assets/mascot/*.webp`, `mascots.json` or `mascot-groups.json` by hand,
  as the next export overwrites them (ADR 0027, 0028).
- A new mascot file type that the app reads must be added to
  `tools/build-mascot-pack` and to the pack check in
  `tools/verify-bundle`.
- Never edit `assets/app-icon/compiled/` or the candidates' generated
  files by hand. After a change of the app icon, the DMG background or
  the README banner, follow the README in its folder under `assets/` and
  commit what the recipe writes.
- Outputs of tools whose version the repository pins are built, not
  tracked. Outputs of unpinned tools are tracked with their sources. A
  guideline, decided per case (ADR 0030).
- The repository has no script that calls an image model.
- Provenance in tracked files carries dates only, no times of day.

## Dependencies

- Check the licence of a dependency before adding it and before every
  update of it, for the exact version that lands, together with the
  dependencies it pulls in. A new release can change the licence:
  `evalexpr` went from MIT to AGPL-3.0-only with 12.0.0. This covers
  crates and the dependencies of gadgets.
- Read the licence from `cargo metadata` (`license` field) or the
  package's `LICENSE` file, not from the latest release's page.
- Permissive licences that allow shipping the app under MPL-2.0 (MIT,
  Apache-2.0, BSD, ISC, Zlib, MPL-2.0 and the like) are fine. GPL, LGPL,
  AGPL, other copyleft licences and packages without a licence need the
  maintainer's decision before they are added.

## ADRs

Record decisions in `docs/adr/`:

- Create: `EDITOR=true adrs new "<title>"`, then fill Context, Decision,
  Consequences and set Status to `Accepted`.
- Link changed ADRs both ways, below the status: `Amends [N. Title](file)`
  in the new one, `Amended by [N. Title](file): <what changed>.` in the old
  one. The text after the link is half a sentence in the same line. It says
  what of the old ADR no longer holds, or what the new one adds (ADR 0127).
- An ADR of which nothing is left gets the status `Superseded` and the link
  `Superseded by [N. Title](file)`. The new one links it with `Supersedes`.
- Write these links by hand. `adrs link`, `adrs new --link` and
  `adrs new --supersedes` remove from the older ADR every link that text
  follows.
- Record only what was decided; no invented rationale.
- A changed decision gets a new ADR, linked both ways at the top. The text
  of the old one stays. A name, a path or a tool that changes without
  changing the decision is corrected in the ADR.

## Releases

Follow `docs/releasing.md`, "Making a release", step by step. On top of
it:

- Releases are made locally on the maintainer's Mac, never from CI. No
  signing secret goes to GitHub (ADR 0024).
- Never print or read the updater key or its password
  (`TORCHSNAP_UPDATER_KEY_PATH` and `TORCHSNAP_UPDATER_KEY_PASSWORD` in
  `release.env`).
- Run `release-build` with the sandbox disabled. Notarization and signing
  timestamps need Apple's servers.
- From `release-build` until `release-publish` has finished, change
  nothing in the main checkout. Prepare other changes in a worktree.
- Docs and website changes for unreleased work go to the `next` branch of
  torchsnap-docs or torchsnap-web, never to their `main` (torchsnap-docs
  ADR 0003, torchsnap-web ADR 0007).
