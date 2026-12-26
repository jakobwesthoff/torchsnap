---
title: "Decide that `torchsnap-ui` is Torchsnap's own component crate and not a library for others"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [cleanup, simplification]
---
# Decide that `torchsnap-ui` is Torchsnap's own component crate and not a library for others

From the cleanup review of 2026-12-26, found by one reviewer and checked in ADR 0033 and the code. Two older todos each end in the same open question, whether the ui crate is meant for reuse outside Torchsnap or for a second colour set. ADR 0033 answers it in both directions. One decision settles both todos and a third small case.

## Changes a decision

ADR 0033 (Build the UI in GPUI and split the host into crates with a fixed layering), section "The ui crate".

- **What it says.** First: "Seams that only another project needs (icon and font injection, per-platform keymaps, a rename, the gallery behind a feature) are added when a second consumer exists". Then it decides such seams all the same:
  - "`Theme::install(ThemeSet, cx)` replaces the colours of both appearances."
  - "`ShortcutRecorder` takes a `RecorderText` for every string it shows or speaks."
  - "The ui crate names none of the words Torchsnap, gadget, launcher, React and Tailwind outside its gallery, test support, theme, `lib.rs`, `assets.rs`, `released.rs` and test modules."
- **What it wanted.** Components free of the product, at a time when they were ported from React.
- **What it costs today.** 353 lines of word scanner, a theme that is stored twice, and a struct with seven texts and two function pointers that the app fills once (`recorder_text` in `crates/torchsnap-app/src/shared/shortcut_section.rs`). A comment in the crate may not say who uses a component.
- **Why change it.** There is one consumer. The dependency rule already keeps the crate free of product code.
- **What would be lost.** Moving the crate into another project would need a cleanup first.
- **The amending ADR would say:**

  > `torchsnap-ui` holds the components of Torchsnap. What keeps it independent is the dependency rule: of the `torchsnap-*` crates it may use `torchsnap-ui-kit`, `torchsnap-markdown` and `torchsnap-link`. It is not prepared for a second consumer. It has no installable theme and no ban on product words, and a component takes its texts from its caller only where two callers need different ones. When a second consumer appears, the seams are added then.

## What follows

- The two todos below need no further discussion and can be done.
- `RecorderText` goes. The strings of `recorder_text()` move into `crates/torchsnap-ui/src/controls/shortcut_recorder.rs`, and `ShortcutRecorder` loses the parameter. The gallery's `sample_recorder_text` and the German text in `shortcut_recorder_tests.rs`, which exists to show that texts can be replaced, go too. The app's tests and the screenshots hold the wording.

## To decide

Say yes or no to the paragraph above. I recommend yes.

`RecorderText` is the weakest of the three cases. An open todo wants a framework for translations early. If that comes soon, leave the struct until it is known how texts are looked up.

Best argument against it: the word ban keeps app concepts out of component names, and that did its work during the port.

Effort: small.

## Relations

- Relates to: [Drop the rule that the ui crate may not contain the words gadget, launcher, torchsnap, react or tailwind](01M8MM4WPF09XZQTTDFEN1135M-drop-the-rule-that-the-ui-crate-may-not-contain-the-words-gadget.md), which waits for this answer
- Relates to: [Remove the installable theme set that only its own tests install](01M8MKNRYCNMM7SEYA3MSBF5XN-remove-the-installable-theme-set-that-only-its-own-tests-install.md), which waits for this answer
- Relates to: [Add an i18n framework early, with English as the only locale](01KMH1AH0J1C2CX7PA39RMP7K1-add-an-i18n-framework-early-with-english-as-the-only-locale.md), which bears on `RecorderText`
