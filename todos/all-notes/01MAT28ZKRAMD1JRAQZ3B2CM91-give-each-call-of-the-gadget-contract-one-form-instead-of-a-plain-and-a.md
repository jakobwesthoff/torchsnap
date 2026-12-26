---
title: "Give each call of the `Gadget` contract one form instead of a plain and a stamped twin"
kind: refactor
component: gadget-host
origin: review
tags: [cleanup, simplification, api-design]
---
# Give each call of the `Gadget` contract one form instead of a plain and a stamped twin

From the cleanup review of 2026-12-26. Four reviewers found it independently. Read in the code at `24206be76`, not tried. Four calls of the native gadget contract exist twice, and the host calls only one of each pair.

## What is there now

`crates/torchsnap-gadget-services/src/host_api/gadget_contract.rs`:

- `Gadget::handle_shortcut` and `handle_shortcut_stamped`
- `Gadget::settings_action` and `settings_action_stamped`
- `ErasedSearch::search` and `search_ordered`
- `ErasedSearch::execute` and `execute_stamped`

The longer form takes one more argument (`Option<UserStamp>` or `SearchOrder`), and its default body drops the argument and calls the short form. The host (`crates/torchsnap-gadget-host/src/lib.rs`) calls only the longer forms. The built-in gadgets implement the short ones. The WASM bridge (`crates/torchsnap-gadget-runtime/src/bridge.rs`) implements the longer ones and then has to implement the short ones as forwards with `None` or `SearchOrder::Latest`, bodies that nothing in production calls. A gadget or test double that implements the wrong one of a pair compiles and silently loses the stamp or is never called; one double in `host_services_tests.rs` panics in the short form to guard against that.

## Target

One method each: `handle_shortcut(id, stamp)`, `settings_action(item, stamp)`, `search(query, matched_prefix, order)`, `execute(command, stamp)`. The typed `Search` trait of the built-in gadgets stays as it is, since the blanket `impl<T: Search> ErasedSearch for T` drops the extra argument in one place. Only the direct implementers get an unused `_stamp`: the clipboard's `handle_shortcut` and the `settings_action` of the built-in gadgets that have one.

## Size

Counted with `rg`: outside tests 2 definitions of each long form (trait and bridge) and 3 to 9 of each short form; in test files about 15 implementations in all. Four trait methods, four bridge forwards and the guard in the test go, about 60 lines.

## Watch out

Do it before the scripted native gadget for the host tests, whose double would otherwise implement both twins. While in the file, fix its stale comments (see the todo about dead code and stale comments at this border).

## Against it

Jakob wants the native gadgets to become WASM gadgets soon. If all of them move, the trait changes anyway. The commands gadget is likely to stay, and the bridge implements the trait in any case, so the pairs do not go away by themselves.

## Not part of this

Three setters of the same trait (`set_crash_hook`, `set_host_notes`, `set_effect_sink`) could become one `connect(HostLinks)`. One reviewer proposed it. The three links come from different places and times of the host's start, so merging them means reordering the slot's construction for two methods less. Not worth it.

## Relations

- Relates to: [Give the host tests one scripted native gadget instead of seventeen gadget types](01M8MKGJDDGRM9FFHTXNDYD8J3-give-the-host-tests-one-scripted-native-gadget-instead-of-seventeen.md), cheaper after this
- Relates to: [Work out what each native gadget needs to become a WASM gadget](01M8PK5RVBMFC425XYDTZQZ6ZV-work-out-what-each-native-gadget-needs-to-become-a-wasm-gadget.md), which decides how long the native side of the trait lives
