---
title: "Clear Tauri and rewrite leftovers from repository files and code comments"
kind: chore
component: project
impact: low
origin: review
tags: [gpui-rewrite, rewrite-review, tooling]
---
# Clear Tauri and rewrite leftovers from repository files and code comments

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (findings S3-11 and O1-12, at `542da996`). Small leftovers from Tauri and from the rewrite itself, each checkable on its own. `src/` and `src-tauri/` no longer exist.

## Scope

- `.gitignore`: lines around 1-14 and 19-21 hold JavaScript entries (`npm-debug.log*`, `yarn-*`, `pnpm-debug.log*`, `lerna-debug.log*`, `node_modules`, `dist`, `dist-ssr`, `*.tsbuildinfo`) in a repository without `package.json`; lines around 55-57 name `tools/mascot-size-sheet` and `tools/normalize-mascot-size`, which do not exist.
- `Justfile` (around lines 17-20): the comment "Recipe files the GPUI rewrite's release packages create. Until each exists, its optional import keeps every other recipe working" is stale, since `bundle.just`, `sign.just`, `dmg.just` and `rehearse.just` exist. `import?` now hides a deleted or misnamed file until a recipe is called (`fullcycle` would fail at its last step with "unknown recipe bundle-smoke").
- Root `Cargo.toml`, the comment above `[workspace.dependencies]`, cites "plans/gpui-source.md in the experiment logbook", a path outside the repository. The pin reason belongs in an ADR or the comment itself.
- `crates/torchsnap-app/src/adapters/core.rs` module doc (around lines 5-11) says start-up is the Tauri `setup` "minus everything that belongs to windows the GPUI build does not have yet: gadget installation, the settings and update windows", and that the data directory is "the Tauri build's … they must not run at the same time". All three exist and start from this function. Rewrite it to what it does: open core on the `app.torchsnap` profile (which 0.16 also used), return the ports and the shutdown, keep the settings store opening apart for the install start-up.
- Code comments citing files that no longer exist (provenance notes: name a commit, for example `main@<sha>:src/launcher/Launcher.tsx`, or drop the path): `crates/torchsnap-app/src/ports/launcher.rs:7` (`src-tauri/src/commands/types.rs`); `adapters/core.rs:105` and `:374-375` (`RunEvent::Exit in src-tauri/src/lib.rs`); `windows/launcher/mod.rs:10`, `:67`, `:314-315` (`src/launcher/*.tsx|ts`); `windows/launcher/results.rs:8-10`, `:210`; `windows/launcher/actions.rs:6`; `windows/launcher/placement.rs:8` (`monitor_placement.rs`); `windows/launcher/session.rs:196` ("the Tauri build's hidden page"); `shared/launcher_parts/slots.rs:7`, `mascot.rs:11` and `:197`, `launcher_mascot.rs:5`, `mascot_info_overlay.rs:5-6`, `mod.rs:11`; `tokens.rs:17-19` (`LogItemRow.tsx`); `crates/torchsnap-platform/src/macos/hotkeys.rs:61` ("as the Tauri host does", present tense); `bridge/main_thread.rs:23` ("The Tauri build waits as long", present tense). Line numbers at `542da996`.
- These stay as they are, since they explain compatibility with 0.16 profiles: platform `lib.rs:155` and `macos/login_item.rs` (LaunchAgent), `macos/single_instance.rs:15`, `settings/pages/host_pages.rs:40` and `:193`, `adapters/core.rs:61` and `:396`, `main.rs:30`, `shell/spec.rs:27`, `macos/tray.rs:6`.

## Done when

The items above are fixed; the `import?` lines are plain `import` (or the comment says why they stay optional). Optional guards: a tools/tests check that no `import?` target is missing and that every path named in `.gitignore` comments exists.

## Added 2026-11-17 from the gadget UI research

- `crates/torchsnap-core/src/wasm/bindings.rs` around lines 212-217 still says `torchsnap-app` has no handler for gadget asset URLs and shows the fallback icon; commit 0af57c6f made relative entry icons resolve.
- The WIT comment on favicons (around line 680 of the gadget world in `gadgets/gadget-sdk/`) is out of date the same way (research section 10 item 4).
