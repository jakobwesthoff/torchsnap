---
title: "Correct the comments that contradict the code or cite documents nobody can find"
kind: chore
component: project
origin: review
tags: [cleanup]
---
# Correct the comments that contradict the code or cite documents nobody can find

Several comments sit on the wrong item, describe an earlier design, or cite sections of planning documents that are not in the repository under those numbers. Some are in the files a new reader opens first. From the cleanup review of 2026-12-26: several reviewers found parts of this list independently, and every entry was compared with the code. Only comments, one error text and one changelog line change.

Do it before the file splits that other todos propose, so that the moves carry correct text. The sections can be done one at a time.

## Gadget crates


`crates/torchsnap-gadget-host/src/lib.rs`:

- The doc comment of `GadgetSlot` stands on `SlotLinks`, which therefore has two, while `GadgetSlot` has none.
- The doc comment of `set_console` stands on `console`.
- The heading "Inline views" stands above the functions for the bundled ids, and the heading "Tests" above `settings_pages_of`.
- `ProvisioningContext` names `lib.rs::setup`, which does not exist here. The app builds the context.
- `handle_setting_changed` names `gadget_host/settings_dispatch.rs`; the file is `settings_dispatch.rs` in the same crate.
- `initialize_and_start` says it enables the gadgets and spawns the shortcut reactor. It does neither: `start_gadgets` and `start_shortcut_reactor` do.

`crates/torchsnap-gadget-runtime`:

- The header of `src/bridge.rs` says the component is compiled at construction, and `README.md` says "when the gadget is registered". The doc of `WasmGadgetBridge::new` is right: the first enable compiles it.
- `src/runtime/instance.rs`: the docs of `WasmGadgetInstance` and of its search call explain the latest-wins rule with a blocking `website-metadata::lookup`. No import blocks on the network any more (ADR 44), and `lookup` reads the cache. The rule itself stays, since a search still waits for the store behind another call.
- `src/runtime/instance.rs`: the line "The WIT form of a queued event." stands on `event_list`, which it does not describe.
- `src/runtime/lane.rs`: `LaneTarget::deliver` says it marks the outcome as handed over. The guest target only checks that the request is done; the instance marks it later, once it holds the store.

`crates/torchsnap-gadget-services`:

- The header of `src/caps/command.rs` describes a `run()` that does its work inside `block_in_place`. There is a `start()` that returns a future, and the file does not use `block_in_place`.
- The doc of `STALE_SPAWN_DIR_TTL` in the same file says "a call lasts at most a minute". `MAX_COMMAND_TIMEOUT_MS` is 30 minutes. The value of one hour is still above it, so only the sentence is wrong.
- `src/host_api/gadget_contract.rs` says the native gadgets live in `gadgets` (they are in `torchsnap-builtin-gadgets`) and that `disable()` runs during `RunEvent::Exit`, a Tauri event.
- `src/gadget_source/path_safety.rs` says `validate_gadget_path` is in `source.rs`. It is in `gadgets/gadget-manifest/src/gadget_path.rs`.

`crates/torchsnap-storage`:

- The headers of `src/lib.rs` and `src/sql_storage.rs` present `SqlStorage` as the database of a gadget and speak of a future WASM boundary. A WASM gadget's database is a `GuestDatabase`; `SqlStorage` serves the host's own stores and the built-in gadgets.

`crates/torchsnap-install`:

- `src/permission_groups.rs`: the line "The entry of a grant with nothing but a sentence." stands on `database_text` and belongs to `plain`.

Left from the one-crate and the Tauri time:

- `crates/torchsnap-gadget-runtime/src/bindings.rs`, "Icon resolution on the response path": "so a handler of the gadget asset URI scheme can serve them". No such handler exists; the app's launcher adapter parses the string.
- `crates/torchsnap-gadget-services/src/gadget_source/source_registry.rs`: "read by the protocol handler on every asset request". The readers are `CoreLauncher` and `CoreGadgets`.
- `crates/torchsnap-builtin-gadgets/src/lib.rs`: "re-exported here so the app can keep naming it through `gadgets`" (goes with the re-export, see the todo about import paths).

## App and UI crate: in the wrong place

- `crates/torchsnap-app/src/shell/registry.rs`: the paragraph about the theme above `close_through_the_registry` belongs to `follow_appearance`.
- `models/gadgets.rs`: the doc of `stats` stands above `port()`.
- `crates/torchsnap-ui/src/text/text_field.rs`: "Selection, marked range and the rest, for reading." stands above `set_active_option` and belongs to `state()`. "A disabled field ignores keys" stands above `set_preview_source` and belongs to `set_disabled`.

## App and UI crate: not true any more

- `windows/launcher/mod.rs`, module doc and content observer: "`render` only reads". It paints the view, moves the focus and sets the active option. Goes with the todo about the launcher's page linked below.
- `adapters/launcher.rs`, module doc: post actions "fold into the two the launcher acts on". `PostAction` has four variants. The sentence about match offsets does not fit either, as `convert_entry` passes them on unchanged.
- `windows/settings/pages/mod.rs`: "TODO: S3, S4, S5 and S7 fills this module", and `pages/gadgets.rs`: "TODO: S6 adds the install area". Both are done.
- `windows/settings/pages/general.rs`: the reason for `GeneralHost`, that some windows could land later.
- `start.rs`: "an owner fills its function and touches no other step".
- `shell/spec.rs`: `ShellError::ScreenshotNotWritten` says "the window did not open", although the window was open and only the file could not be written. Its test in `spec_tests.rs` changes too.

## Citations nobody can follow

- "architecture section 5.6", "LG1 design 8.5" and the like, in about 20 files. No document in the repository has these section numbers.
- "start step 14" and the like. `start.rs` numbers no steps.
- Numbers of review findings, such as "(F6)", "finding S4" or "O12", mostly in tests and in the gadget crates.

Cite the ADR where one says the same (15 for settings pages, 34 for keys, 37 for the console, 39 for threads). For a start step, name the method. Otherwise delete the citation and keep the reason the comment gives.

```
rg -n "architecture section|section [0-9.]+ of the architecture|LG1|start step|\(F[0-9]+\)|finding S[0-9]" crates gadgets
```

## Elsewhere

- `crates/torchsnap-platform/src/macos/mod.rs`, module comment: says a service without an implementation is wired to `Unsupported` with a TODO beside it. There is no such service and no TODO.
- `CHANGELOG.md`, 0.17.0-beta.5: names `just bench-view`. There is no such recipe; the script is `tools/bench-view`.

## Optional: a rule for it

AGENTS.md says how to cite a todo and nothing about other documents. A line such as "A comment cites an ADR or a todo, never a section or finding number of a plan" would keep this from coming back. This adds a rule, so it needs the maintainer's word. The rest does not wait for it.

## Done

The search above finds nothing in comments any more, and every comment listed here is corrected or gone.

Effort: medium.

## Relations

- Relates to: [Write the app's start order as one function instead of a trait with a recording fake](01M8MK5ZAKEJMWW2JK0SK9NE40-write-the-apps-start-order-as-one-function-instead-of-a-trait-with-a.md). If that comes soon, leave the start steps to it, since the methods go.
- Relates to: [Fit the launcher's page and ask for its icons where the content changes instead of in an observer of itself](01M8MKNRQ2A08BPF4Z5XPCK7E8-fit-the-launchers-page-and-ask-for-its-icons-where-the-content-changes.md), which makes "`render` only reads" true.
