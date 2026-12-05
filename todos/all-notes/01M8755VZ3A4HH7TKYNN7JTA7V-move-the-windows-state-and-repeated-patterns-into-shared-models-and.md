---
title: "Move the windows state and repeated patterns into shared models and components"
kind: investigation
component: ui
origin: discussion
tags: [gpui-rewrite]
---
# Move the windows state and repeated patterns into shared models and components

The windows in torchsnap-app have more code than the whole UI library
(2026-11-24, production lines): launcher 5 950, settings 4 527, console
1 885, welcome 849, update 609; together 16 756 against torchsnap-ui's
14 412. Jakob: plugging UI components together should not take that much;
the windows hold much state and repeat much that belongs in one reusable
place. The review split each window into rendering, state and glue and
found the repeated patterns below. This todo holds the part that is not
done yet.

## Done (2026-11-25)

- The screenshot test helper: `Scene::new`, `check_both` and
  `assert_both_appearances` (`torchsnap-ui` `test_support::screenshot`,
  app `test_support::screenshots`), used by every window's screenshot
  tests.
- Welcome on `Section`, `SwitchRow` and `Label`; its own switch row is
  gone.
- Update on `Label`; its notes cache lives in `UpdateModel`.
- Of the window shell, only what two or more windows share is extracted:
  `FocusCycling::focus_cycling` (update, welcome, console, settings) and
  `shell::spec::centered_options` (update, console). Bindings, services
  and init differ per window and stay there.
- Later (checked 2026-12-01): the gadget view code is split into separate files and lives under
  `crates/torchsnap-app/src/windows/launcher/` (`view.rs`, `view_stack.rs`
  and others) and `crates/torchsnap-app/src/views/`; `shared/gadget_view`
  is gone (`4e025c4b8`).

## Remaining (sizes are the review's estimates)

- Declarative General and Developer settings pages (300 to 400 lines,
  M). `host_pages.rs` already does Appearance, Frecency and Website
  Metadata this way. Gaps to close first: a toggle backed by
  `LoginItemModel`, an Escape row whose description follows the chosen
  value, a read-only path line with an Open action. Emblem and About stay
  hand-built. Host-only items go on the host side of the page model, not
  into the gadget manifest format.
- Notice and banner merge, with one save-failure model (100 to 130
  lines, S to M): `Banner` and `LauncherNotice` carry the same fields; the
  save failure's wording and retry rule sit in two windows. The launcher
  notice has its own look (one line, cut text), so the merge is a style.
- A timed "Copied" feedback helper (about 100 lines, S): console
  `mod.rs` hand-rolls what `CopyButton` does, and the launcher, the mascot
  overlay and `page_view` repeat the "show for N ms then hide" timer.
- Smaller items (about 150 lines together, S): one `Services` build for
  the settings pages, the login item read and its error wording on
  `LoginItemModel` (welcome and General say the same thing in different
  words), the `install_fixture` and `AppState` setup that the welcome
  and settings screenshot tests repeat (about 40 test lines).
- The launcher: a window-scoped model (`session.rs` F6). A `NoticesModel`
  (3 fields, about 110 lines, M) and a `ViewSessionModel` for
  `OpenedView` (41 fields, L). It saves no lines and gains headless tests.
  Do it after the layout chain fixes (V6, V10).

## Decisions

- 2026-11-24, Jakob: make welcome and update lean in the next round.
  Done on 2026-11-25.
- 2026-11-24, lead: the launcher model comes after the layout fixes of the launcher card chain.
- 2026-11-24, Jakob: split `shared/gadget_view` (done, see above) into separate files and structure components more finely in general, not one file per component. He prefers smaller files over very large ones, as a preference and not a fixed rule: split a file where that makes semantic or architectural sense; a long file is often a sign that the architecture wants a refactor, which is then done when it makes the code better; never split only to make files smaller.
- 2026-11-25, lead: take the shared `Section` and `SwitchRow` look in the
  welcome choices card instead of bending the shared component to the old
  card; text in the type scale takes the scale's line height.

Full report: [Windows review 2026-11-24](_assets/01M8755VZ3A4HH7TKYNN7JTA7V-move-the-windows-state-and-repeated-patterns-into-shared-models-and/windows-review-2026-11-24.md)

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
