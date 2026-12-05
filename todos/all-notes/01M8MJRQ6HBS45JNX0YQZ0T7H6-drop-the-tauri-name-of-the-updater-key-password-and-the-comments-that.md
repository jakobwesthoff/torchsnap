---
title: "Drop the Tauri name of the updater key password and the comments that still describe the Tauri build"
kind: chore
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, tooling]
---
# Drop the Tauri name of the updater key password and the comments that still describe the Tauri build

The release recipe and the signing tool read the updater key's password from two environment variables, the current `TORCHSNAP_UPDATER_KEY_PASSWORD` and the Tauri-era `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. The only reader of that fallback is one `release.env` file on the maintainer's Mac. A handful of comments also still explain code by Tauri mechanisms that no longer exist.

## Finding

The second variable name:

- `just/release.just:42-43` (comment) and `:266-267` (the check accepts either name).
- `tools/sign-update/src/main.rs:24` lists both names; `tools/sign-update/README.md:16`.
- `README.md:382` and `:489`, `CLAUDE.md:218`.
- Tests that pin the fallback: `tools/sign-update/tests/sign.rs:361-469` (five tests set or remove the Tauri name, one checks which name wins when both are set), `tools/tests/test_release_recipe.py:64, 168, 373, 789-791, 1186`, `tools/tests/test_cutover_recipes.py:275-280`.

Comments that describe the Tauri build as if it were present:

- `tools/stage-bundled-archives:7-15`: "the directory `tauri.conf.json` bundles", "the host build script and tauri-build watch the stage".
- `crates/torchsnap-gadget-source/src/source.rs:55-56`: `GadgetSourceKind` is "serialized ... across the Tauri IPC boundary".
- `crates/torchsnap-builtin-gadgets/src/clipboard/storage.rs:674-676`: images are stored as PNG "so Tauri's asset protocol can serve them".
- `crates/torchsnap-gadget-runtime/tests/fixtures/*/README.md`, `manifest.toml` and `lib.rs` headers name `src-tauri/src/wasm/...` as their user.

## Why it is worth less than it costs

The fallback serves one file that one person edits once. It costs a precedence rule ("which name wins"), its tests, and three places of documentation that explain it. The comments cost nothing at run time but send a reader looking for a build script and an IPC boundary that are gone, and two of them (`GadgetSourceKind`'s serde derive, the `.png` extension rule) may guard code that has no reader any more.

## Proposal

Rename the variable in the maintainer's `release.env`, then remove the Tauri name from the recipe, the tool, the docs and the tests. Rewrite the comments to what holds now. While there, check whether `GadgetSourceKind` still needs `Serialize`/`Deserialize` and whether anything still depends on the `png` extension of stored clipboard images; remove what has no reader.

What would break: a release run with an unchanged `release.env` fails at `check_credentials` with a message that names the variable. That is the wanted error.

## Effort and risk

Small. The release recipe tests must be adjusted with it. Do it outside the window between `release-build` and `release-publish`.

## To assess

- Does the comparison "leftover of a migration that finished" hold for the password name, or is there a reason to keep reading old `release.env` files (a second machine)?

The serde derives that the Tauri IPC left on host types (`GadgetSourceKind` among them) are the subject of Opus's todo below; this one keeps the password name and the comments.

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small. Outside a release window.
- The check found what the todo misses: the fallback is a recorded decision (ADR 0080 line 159: the password comes from `TORCHSNAP_UPDATER_KEY_PASSWORD`, then `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, "so `release.env` stays as it is"; ADR 0053 names it too). So it needs an amending ADR and Jakob renaming the variable in his `release.env` on the Mac first. CLAUDE.md names the old variable in the never-print rule and needs the same edit.

## Relations

- Relates to: [Remove the JSON serialization the host types kept from the Tauri IPC](01M8MJNZD74PVHM161DHRJ0SH1-remove-the-json-serialization-the-host-types-kept-from-the-tauri-ipc.md)

Found by Fable in the review of 2026-11-29 (simplification).

## Also found by Opus

More comments and tool texts that describe the Tauri or React build, found in the simplification review of 2026-11-29. They belong with the comment half of this todo:

- `crates/torchsnap-gadget-host/src/lib.rs:1504-1505`: `initialize_and_start` "must be called ... before `app.manage()` stores the host".
- `crates/torchsnap-settings/src/keys.rs:44`: the global shortcut is "a Tauri accelerator".
- `crates/torchsnap-ui/src/theme/metrics.rs:8` and `:39`: the values are "Tailwind's steps, which the React UI uses", "the height of the React buttons".
- `crates/torchsnap-install/src/lib.rs:7-8` ("Ported from `src-tauri/src/gadget_install` ... Tauri state, commands and events replaced") and `:125-128` (`UninstallResult` kept a struct so fields "can be added without breaking the IPC contract"; the type itself goes in `01M8MK6F1Q9ZZ00Z15VCK9BGHQ-return-nothing-from-install-uninstall-and-undo-since-the-app-discards.md`).
- `crates/torchsnap-install/src/permission_groups.rs:8`: "Ported from `src/settings/install/permissionModel.ts`".
- `gadgets/gadget-manifest/src/gadget_path.rs:37-43`: the path guard's reason names "frontend bundles/CSS" and a host that "would gladly serve that to the webview via the gadget protocol".
- `just/tools.just:5`: `memsnap` samples "Torchsnap and its WebKit processes"; `tools/memsnap-report` (around 227-234) groups the report by process name and shortens "com.apple.WebKit.WebContent". With one process the per-process columns are one column, so the grouping can go when the comment does.

A "Ported from ... at <sha>" line is history that `git log` keeps; it can go wherever the code has changed since the port.
