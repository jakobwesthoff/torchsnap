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
  is gone (`402b0aae2`).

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
  The console has two such timers, `copy_all` and `confirm_record_copy` in `windows/console/mod.rs`. `CopyButton::new` takes its text when it is built, so "Copy all" can only use it once it takes a function that makes the text on the click.
- Smaller items (about 150 lines together, S): one `Services` build for
  the settings pages, the login item read and its error wording on
  `LoginItemModel` (welcome and General say the same thing in different
  words), the `install_fixture` and `AppState` setup that the welcome
  and settings screenshot tests repeat (about 40 test lines).
  `PlatformKeySource::new` is built from the same three parts in `windows/welcome/mod.rs`, `windows/settings/pages/general.rs` and `windows/settings/pages/gadget.rs`. A constructor `PlatformKeySource::from_app(cx)` in `shell/key_source.rs` covers all three.
- The launcher: `Launcher` in `windows/launcher/mod.rs` has about 50 fields. No window-scoped model is needed for them. The cuts below each land alone, and in this order no code moves twice (cleanup review of 2026-12-26, read in the code and not tried):
  1. [Give the launcher its services without options and drop the fields nothing reads](01MAT293FWJG0AA8F3GWAGBZWQ-give-the-launcher-its-services-without-options-and-drop-the-fields.md)
  2. [Show the launcher's notice from one value computed from the models](01MAT293K3GRSAJGTXJF4EGQC2-show-the-launchers-notice-from-one-value-computed-from-the-models.md). It replaces the `NoticesModel` planned here.
  3. [Set the launcher's footer line through functions that know when a key clears it](01MAT293Y0CDZX58JJRQ3KZBTX-set-the-launchers-footer-line-through-functions-that-know-when-a-key.md), together with [Let the launcher hand its footer to the hint bar without the wrapper types in between](01M8MKVKPB3BWZ7MTC74X5MQA7-let-the-launcher-hand-its-footer-to-the-hint-bar-without-the-wrapper.md)
  4. [Keep a waiting confirmation and its keyboard in one value](01MAT294187SRKFJF6F5GHQD55-keep-a-waiting-confirmation-and-its-keyboard-in-one-value.md)
  5. [Send every input to a view through one function and move its selection through one method](01MAT293TP3STVHXEYR4TKNTBS-send-every-input-to-a-view-through-one-function-and-move-its-selection.md)
  6. [Record the pictures a frame drew in one function](01MAT294AHV3M8M93WTYZ3DN4H-record-the-pictures-a-frame-drew-in-one-function.md), then [Queue a view's picture decodes in the launcher instead of submitting all and retrying the refused ones](01M8MJX446KM1Q6S9Y1Q6HCPDY-queue-a-views-picture-decodes-in-the-launcher-instead-of-submitting-all.md), whose first step moves the row icons out of `Launcher`
  7. Decide [Draw the search results with the list a view uses instead of a second list in the launcher](01M8MJRXH62MK9KF5P6TZDMYJQ-draw-the-search-results-with-the-list-a-view-uses-instead-of-a-second.md), then [Fit the launcher's page and ask for its icons where the content changes instead of in an observer of itself](01M8MKNRQ2A08BPF4Z5XPCK7E8-fit-the-launchers-page-and-ask-for-its-icons-where-the-content-changes.md)
  8. [Hold a view's actions back by the actionable's table entry instead of comparing subtrees of painted trees](01M8MK4PNC3MDWQMW46D0EGZ29-hold-a-views-actions-back-by-the-actionables-table-entry-instead-of.md)
  9. The open view, described next. It comes after the view session of the launcher and of the settings page has one port, if that is decided.
- The open view as a type of its own (large, last). Its state is in `OpenedView` already, but its methods are on `Launcher`, since they also touch the footer, the field and the confirmation. Move them to `OpenedView` and let them return what the launcher has to do, about `enum ViewOutcome { Footer(FooterLine), GoBack, SetField(String), Ask(Confirmation), EndConfirmation, Close }`, which one function of `Launcher` applies. This needs no entity of its own and gives tests without a window. Judge it again after steps 1 to 8, which take much of the mixing away.

## Decisions

- 2026-11-24, Jakob: make welcome and update lean in the next round.
  Done on 2026-11-25.
- 2026-11-24, lead: the launcher model comes after the layout fixes of the launcher card chain. No such model is planned any more (2026-12-26, see "Remaining").
- 2026-11-24, Jakob: split `shared/gadget_view` (done, see above) into separate files and structure components more finely in general, not one file per component. He prefers smaller files over very large ones, as a preference and not a fixed rule: split a file where that makes semantic or architectural sense; a long file is often a sign that the architecture wants a refactor, which is then done when it makes the code better; never split only to make files smaller.
- 2026-11-25, lead: take the shared `Section` and `SwitchRow` look in the
  welcome choices card instead of bending the shared component to the old
  card; text in the type scale takes the scale's line height.

Full report: [Windows review 2026-11-24](_assets/01M8755VZ3A4HH7TKYNN7JTA7V-move-the-windows-state-and-repeated-patterns-into-shared-models-and/windows-review-2026-11-24.md)

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
