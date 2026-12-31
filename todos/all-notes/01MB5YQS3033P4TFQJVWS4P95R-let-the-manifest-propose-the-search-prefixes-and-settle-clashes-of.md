---
title: "Let the manifest propose the search prefixes and settle clashes of prefixes and shortcuts together"
kind: improvement
component: gadget-host
status: needs-discussion
origin: review
tags: [ux, api-design, config]
---
# Let the manifest propose the search prefixes and settle clashes of prefixes and shortcuts together

A gadget names its search prefixes, such as `=` for the calculator, in its code, so the host learns them only once the gadget runs. Two reviewers of the ADRs proposed on 2026-12-31 that the manifest names them instead. That belongs into the same discussion as letting the user change prefixes, and the same questions come up for the keyboard shortcuts that open a gadget: what happens when two gadgets want the same one, and how the user changes it. The manifest part changes the gadget API, so it has to be settled before 1.0.

## Today

**Prefixes**

- They come from `Gadget::PREFIXES` and `View::PREFIX`, and a manifest with `[gadget] prefixes` is refused (ADR 0047, which gives no reason for choosing the code).
- The prefixes of the bundled gadgets stand a second time in the table `[prefixes]` of `gadgets/bundled.toml`, so that the host can reserve them before those gadgets run. Tests keep both in step.
- A gadget from elsewhere that claims a bundled prefix runs its start first and is refused afterwards.
- The host knows no prefixes of a gadget that is off, so Settings cannot show them and the install review cannot warn of a clash.
- The user cannot change a prefix.

**Shortcuts**

- They come from the table `[shortcuts]` of the manifest, each with a label and a default. The user can change the combination in Settings.
- When two want the same combination, the launcher goes first, then the gadgets in the order they were registered (`plan_shortcuts` in `crates/torchsnap-gadget-host/src/shortcuts.rs`). The later one is not registered, and `ShortcutProblem::TakenBy` names the owner.

## Proposal

The manifest lists the proposed prefixes of the gadget and of each of its views. The host reads them when it loads the gadget, without running it. The table in `gadgets/bundled.toml` goes, and `query.describe` no longer reports prefixes.

Against it: the code of a gadget can need its prefix as well, and a view's prefix would stand apart from the view. Whether the SDK can take the constant from the manifest was not checked.

## To decide

1. Do prefixes move to the manifest?
2. Do prefixes and shortcuts follow the same rules for a clash, for the user's own choice and for what Settings and the install review show? For prefixes it is decided that a user's choice that clashes is refused in Settings, naming the owner (see the first relation).
3. Who wins between the defaults of two gadgets: the order they were loaded in, the order they started in, or neither until the user chooses?

Effort of the manifest part: medium. It touches the manifest rules and their schema, the WIT, the SDK, the loader, the install review and the bundled gadgets with prefixes.

## Relations

- Relates to: [Let the user change a gadget's prefixes in Settings](01M9X8SWEJFSEF0BJ6Y2JAR5CJ-let-the-user-change-a-gadgets-prefixes-in-settings.md), with the decisions made so far on the user's choice
- Relates to: [Give a shared prefix to the gadget loaded first instead of the one that started first](01M8MJK84WK6PFW85Q61PVNKKH-give-a-shared-prefix-to-the-gadget-loaded-first-instead-of-the-one-that.md), the rule between two defaults
- Relates to: [Build a keybind system with user rebinding and gadget shortcuts](01KMH12N6R0MQ94RWAV32ECZDN-build-a-keybind-system-with-user-rebinding-and-gadget-shortcuts.md), the shortcuts, with more kinds of keys
- Relates to: [Make both gadget packages 1.0.0 with the additive-only promise](01M7V7V4PMH270VXMTR8972F2S-make-both-gadget-packages-1-0-0-with-the-additive-only-promise.md), before which the manifest part has to be settled
