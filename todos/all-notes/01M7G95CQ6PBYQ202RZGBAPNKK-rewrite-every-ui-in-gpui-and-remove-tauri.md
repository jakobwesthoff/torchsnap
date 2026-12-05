---
title: "Rewrite every UI in GPUI and remove Tauri"
kind: plan
component: project
origin: discussion
tags: [gpui-rewrite, migration]
---
# Rewrite every UI in GPUI and remove Tauri

Decided 2026-11-15 in the GPUI experiment session (Jakob, several asqr rounds). The launcher experiment showed GPUI at 165 MB with the launcher visible against 279 MB for Tauri, and 35 MB idle after a dismiss against 164 MB. Jakob then ordered a rewrite of every Torchsnap UI (launcher, settings, welcome, update window, dev console) in GPUI, and the removal of Tauri and the React frontend, released once at parity. This todo is the entry point for that work: the goal, the binding decisions, where the planning lives and the order of the steps. The steps are the todos that point at this one with `Part of`. Jakob asked for this tracking explicitly (asqr round 4) so the migration can continue in later sessions without losing knowledge.

## Where everything lives

The planning is outside this repository, in the logbook directory `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/` (called LOG below). It is a local directory and not in git, so everything needed to continue is repeated in the todos. If LOG is gone, the todos and the branch are what remain. On the Linux machine the same directory is `/home/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`.

- `LOG/README.md`: start here (state, git state, how to run the experiment).
- `LOG/decisions.md`: every settled question with who, when and why. The rewrite starts at the entry of 2026-11-15T19:18.
- `LOG/plans/rewrite-plan-architecture.md` ("ARCH"): the binding architecture, decisions D1 to D22, crate and module tree, ports and bridge, window shell, component library, settings pages, testing contract, documentation rule, agent checklist.
- `LOG/plans/rewrite-plan-packages.md` ("PKG"): 73 work packages in 11 waves with owned paths, needs, acceptance and doc notes. The step todos cite its package ids (F1, S5, R6 and so on).
- `LOG/plans/rewrite-plan-release.md` ("REL"): bundle, signing, notarization, DMG, release recipes, updater module, macOS minimum, gates and CI, update rehearsals (packages R1 to R12).
- `LOG/plans/rewrite-plan-docs.md` ("DOCS"): ADR registry (numbers 0073 and up, renumbered on 2026-12-05 when the ADRs were consolidated into 0001 to 0065), todo sweep plan, documentation rule, sibling repositories, evalexpr fix (packages X1 to X8).
- `LOG/plans/rewrite-plan-changes-1.md` and `rewrite-plan-changes-2.md`: Jakob's binding answers of rounds 2c and 4, summarised below.
- `LOG/plans/rewrite-review-ledger.md`: the adversarial review of the four plans (about 100 findings, all settled, 2026-11-15 around 20:05). Its agreed fixes win over the plan text where they differ, and an editor agent was applying them to the plan files; read the ledger next to a plan file.
- `LOG/for-jakob.md`: what needs Jakob at the machine, the decisions the lead took for his review, person-only checks.
- `LOG/plans/rewrite-research-*.md` (launcher, settings, windows, host, release, docs, GPUI gaps), `LOG/plans/spike-{tray,updater,bundle}.md`, `LOG/plans/research-sparkle-rust.md`, `LOG/plans/rw-probe-screenshots.md`, `LOG/plans/rw-pin-raise-log.md`: research and probes behind the plans.
- Code: branch `gpui-rewrite`, worktree `/Users/jakob/Development/github/jakobwesthoff/torchsnap-rewrite`. It was created from `gpui-ui` (3a2b622f, the experiment crate `crates/torchsnap-gpui` and `crates/torchsnap-core`) with `main` merged in, plus the evalexpr fix (1ed8af03) and the off-screen screenshot probe (693c55e1). Since 2026-12-05 `main` on GitHub is this branch. Other worktrees (`torchsnap-gpui`, `torchsnap-gpui-ui`, `torchsnap-gpui-kit`, `torchsnap-rw-f1`, `torchsnap-rw-pb2b`) hold the experiment, the Kit trial and package work in flight at 2026-11-15 20:00.
- Docs: torchsnap-docs branch `gpui-rewrite` (from `next`) holds 12 doc todos filed from DOCS section 4.5; more follow as behaviour settles.

## Goal and scope

One GPUI application (Rust, macOS first, Linux later) replaces the Tauri app and every React window. All windows are native GPUI windows with native title bars. The host core stays and becomes the Tauri-free library `torchsnap-core`. One release at parity through the existing update feed so 0.16.x users update automatically. The first release from this code is 0.17.0 (the version is 0.17.0-beta.3 on 2026-12-05).

## Binding decisions

From Jakob (asqr rounds, 2026-11-15 from 19:18):

- GPUI comes from Zed git. On 2026-11-15 the pin stayed at Zed commit `faf8f0b6980205ca2659af174790a212ae3c416a`: the next commit used an unstable Rust feature and nothing newer built on stable Rust 1.98.1 (`LOG/plans/rw-pin-raise-log.md`). No nightly, no patched gpui_macos. On 2026-12-04 the pin moved to Zed `2ef6b6b4` with Rust 1.100.0, still stable, and macOS 12 became the minimum (ADR 65).
- GPUI Kit: no dependency. Foreign code (GPUI examples, Kit) is read as a template. Copying a small Apache-2.0 piece is allowed only when it saves massive time or trouble, with a source and licence comment, a THIRD-PARTY-NOTICES entry and a note in the agent's report. Nothing from Zed's GPL crates.
- New branch from `gpui-ui`, one release at parity ("get through fast first, then look again").
- Updater: own module on the existing feed and key, with an own update window. Sparkle was checked (it can be used from Rust) and stays a possible later backend behind the updater seam. Updates reach 0.16.x users automatically; the macOS minimum is raised with feed-side protection for old Macs.
- Theme follows the OS only (no preference, no toggle). Settings design is free: close to native macOS, light and dark, roughly the existing colour scheme. Inter is the font in every window, embedded in the binary, no system font.
- Gadgets: custom gadget views are out for now (accepted loss). Gadgets declare their settings in the manifest as a full schema (fields, actions, stats) and the host renders consistent generic forms. An unknown item type makes the manifest invalid (rejected with a clear error). The three bundled gadgets are migrated. Calculator and clipboard may not fully work until the gadget UI design exists. The TypeScript gadget SDK is deleted at removal.
- Four crates were confirmed: `torchsnap-core`, `torchsnap-platform`, `torchsnap-ui`, `torchsnap-app`. Splitting further was the lead's call; the root workspace has grown to 22 crates with a fixed layering that `crates/torchsnap-architecture` checks (ADR 0033).
- Accessibility is best effort; every gap becomes a todo tagged `accessibility`.
- evalexpr AGPL problem is fixed inside the rewrite (done: pinned `=11.3.1`, MIT).
- No selectable text anywhere, copy buttons instead (Jakob: a copy button in the console is enough, "wahrscheinlich sogar besser").
- Dev console is opt-in through a setting. Off means nothing is collected (no ring buffer), the tray item and launcher entry are hidden, host errors go to the console when on. A crash writes `crash.log` and shows a one-time note in the console. Logging and the console may be redesigned freely (see the logging step).
- Release notes in the update window are a Markdown subset. Jakob's project patine (`/Users/jakob/Development/github/jakobwesthoff/patine`, MPL-2.0) was checked: it renders lines wrapped to a column count and keeps no link targets, so the GPUI renderer uses `comrak`, the parser patine uses, into an own block model.
- Text editing: word moves, Shift selection, undo and redo. Keyboard beyond the macOS standard is the lead's call at realistic complexity.
- The app stays an Accessory app. Seasonal mascots are fully ported, the mascot overlay is ported, mascot files move to `assets/mascot/`. Styled DMG via dmgbuild. Full install scope with restart after install. English only. Restart after install kept.
- Welcome preview uses real launcher components if cheap, otherwise only the mascot (and todo `01M3A6B1D9W8A0TEC6Y4QD9S1A` stays open).
- Public wording in torchsnap-docs and the website is left unchanged for now. Every behaviour change is documented at least roughly as soon as it is decided (doc notes), and filed as doc todos on the torchsnap-docs `gpui-rewrite` branch, one per thing whose final look and behaviour is settled.
- Control API gains a command that renders a window to a PNG (`window.screenshot {id, path}`, the in-process renderer of the screenshot probe), owned by the control package. Rendering the docs screenshots is not part of the rewrite.
- Product and taste questions while Jakob is away: Claude decides and marks them "decided by Claude, for review" in `LOG/for-jakob.md`.
- Gates are lighter for the rewrite (`LOG/plans/rewrite-test-policy.md`): failing test first and run alone, per commit fmt plus clippy on touched crates plus filtered tests, the full check before delivering a package and after merges.

Decided by Claude for Jakob's review (2026-11-15): launcher footer says "view not available yet" for a custom view; the dev-only mascot debug panel is not ported, each draw is logged as a debug record instead; `mascot_mode` becomes one three-way choice (Off, Full, Sidekick) and the settings schema gains `enabled_when` with several conditions; gadget settings actions and stats use the existing gadget message channel with a reserved name prefix, no WIT change; `torchsnap-core` joins the new root workspace while `src-tauri` keeps its own lockfile until removal.

Architecture facts the steps rely on (details in ARCH): core owns truth and models mirror it, views only read models; one port trait per model with a fake; two crossing points between tokio and the GPUI foreground (`pump`, `call`); every window exists only while shown (the `order-out` hide mode is deleted); windows are modules of `torchsnap-app` and never import each other; components are controlled and know nothing about Torchsnap; platform code sits behind traits with fakes; core modules leave `src-tauri` by copy, not move, so the Tauri build on the branch keeps compiling until removal.

Changes the review ledger made to the package plan, which a step todo repeats where it matters: the pin raise package (PB1) is gone and F0 folded into F1; the early mascot move (X4) moves to the removal wave; `VisualTestAppContext` is replaced by the headless screenshot harness of probe 693c55e1; the single-instance guard runs first in `main()`; settings writes go through one ordered writer with per-key coalescing; only `torchsnap-app` carries the release version.

## State (2026-11-16, open list updated 2026-11-20)

Merged on the integration branch: the four-crate skeleton and gates, the platform services, the bridge, models, window shell and control API, the component library, the update engine, installer and window, logging and the dev console, the settings window with every page, the gadget install flow, the welcome window, the launcher at parity with seasonal mascots, bundle, signing, DMG and archive tools, the removal of Tauri and the React frontend (ADR 0035), the release log file (ADR 0040) and the accessibility passes. The step todos of those parts are closed; their person-only checks moved into the verification todo.

Open, as todos that point here with `Part of` (updated 2026-11-20):

- "Verify parity, accessibility and memory before the GPUI release": the checks that need Jakob at the machine (QA2 parity run, the person checks, the update hops R11, a VoiceOver walk).
- "Check the repository cutover on a fresh clone, a signed DMG and CI": R9 and X4 are merged; a fresh `just start`, a signed DMG from the new recipes and the first CI run remain, the last two waiting for Jakob's go.
- "Finish the ADRs, repository docs and todo sweep after the rewrite": doc notes, the release notes in `CHANGELOG.md`, the CLAUDE.md release order, and X8 after the release.
- "Let the launcher drop in from slightly above and grow into place" (component `ui`).

Closed since 2026-11-16: "Assemble, sign and package the GPUI app without the Tauri bundler" (its recipes, tools and tests are merged; the trial release build is part of the cutover todo), and "Decide how gadgets provide UI without a WebView", decided by ADR 0035 (`cc272614`). That decision overrides two lines above: custom gadget views come back, drawn by the host from a declarative tree, through the plan todo "Finish the declarative gadget API and gadget UI rebuild" and its steps; and gadget settings actions and stats left the message channel for their own calls (step R2, `8993dcf1`).

Other open todos of the rewrite, filed during the sweep: the accessibility umbrella (`01KMH2C7PEM81PX3TWGQHSZ4TJ`) with its gap todos, the Linux build of the GPUI app and the Homebrew cask todo.

The release itself (0.17.0; the version is 0.17.0-beta.3 on 2026-12-05, the beta.2 tag exists locally, no beta is published yet) and the sibling docs and website follow once the open steps close. The 43 React and Tauri todos were deleted or converted by the sweep (the Tauri 3 tracking todo went with them).
