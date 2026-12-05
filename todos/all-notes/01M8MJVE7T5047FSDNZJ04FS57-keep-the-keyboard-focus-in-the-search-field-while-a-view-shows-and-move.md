---
title: "Keep the keyboard focus in the search field while a view shows and move a current stop instead"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, accessibility, api-design]
---
# Keep the keyboard focus in the search field while a view shows and move a current stop instead

A gadget view is driven by two keyboard models at once. The search field keeps the focus and hands its arrows and Return to the view's "active stop", whose selection the host keeps as data. Beside that, Tab moves GPUI's real focus onto the view's stops, each of which keeps a focus handle, and then "the selection that counts" is the focused stop's. Everything that reads the selection has to ask the window which element has the focus, one frame late. One model, a current stop the host keeps as data and Tab moves, would do the same for the user with a fraction of the state.

## Finding

The data model: `crates/torchsnap-ui/src/primitive/keyboard.rs` (`Keyboard`: stops, `active`, the selection per stop, reveal generations). Arrows, page keys, Return and the slot keys are launcher bindings that act on it (`windows/launcher/actions.rs`).

The focus model on top of it:

- Every stop takes a focus handle from keyed state and reports it: `Context::stop_handle` and `takes_stops` (`primitive/mod.rs:431-449`), `FrameReport::stop_drawn`, `focus`, `focused_stop`, `link_focused`, `FocusedStop` (`primitive/report.rs:53-61, 151-173, 212-218`). A tabgroup's handle is tracked by its child's element (`Context::stop_focus`, `tabgroup.rs`, `actionable.rs:95-104`, `div.rs:35`).
- GPUI's Tab walks every handle of the window, so the stops behind an overlay must take none: `Context::behind_overlay`, `stops::shows_overlay` (a second walk of the tree beside the kit's, `primitive/stops.rs:73-93`).
- The launcher learns the focus from the frame before: `OpenedView::content_focused` and `focused_stop` (`view.rs:185-193`), compared in `view_frame` (1031-1036), which redraws once more when either changed "so the next key finds the context it belongs to", and tells the gadget a new selection when the focus moved between stops (1046).
- Key contexts that exist only for it: `CONTENT_FOCUS`, `SCROLLER_FOCUS` (`actions.rs:78, 96`, `view_panel.rs:55-61`), the `ScrollStop` action and its four bindings (`actions.rs:67-73, 125-136`), `Launcher::content_focused`, the footer's "Opens <host>" for a focused link (`view_panel.rs:306-318`).
- `ViewKeyboard::current_stop(window)` (`view_keyboard.rs:76-91`): the focused stop, else the active stop. Because of it, 18 signatures in `windows/launcher/` take `window: Option<&Window>` only to answer "which selection counts": `selected_host`, `selected_entry`, `selected_actions`, `footer_state`, `active_option`, `in_dwell`, `tell_view_selection`, `move_view_selection`, `remembered`, `takes`, `run_view_slot`, `run_view_action` and more. `None` (a test, the control channel) silently means "the active stop".
- The overlay moves the real focus into the dialog and back (`primitive/overlay.rs:45-58`, `overlay/focus_return.rs`), the launcher's focus-lost handler puts it back on the field (`mod.rs:562-582`), and a character typed while a stop has the focus has to find its way back to the field (spec, "The search field").
- The markdown view keeps a focus handle per link and reports the focused one (`markdown/view.rs:208-220, 369`, `primitive/markdown.rs:43`).

`rg 'focused_stop|FocusedStop|stop_drawn|link_focused|behind_overlay|takes_stops|stop_handle|CONTENT_FOCUS|SCROLLER_FOCUS|content_focused|content_stop_focused|scroller_focused|focused_link'` over the product code of the app and `torchsnap-ui`: 82 lines.

Who uses more than one stop today: the built-in clipboard view has a list and a scroll area (`torchsnap-builtin-gadgets/src/clipboard/view.rs:607`), and Ctrl+D and Ctrl+U already scroll that area from the field. The calculator and hello-world each have one tabgroup. No shipped gadget draws a `markdown`, a kit `button` outside a group or an `overlay`; the host's own confirmation is the only dialog, and it has its own key handling (`confirm.rs`).

## Why it is worth less than it costs

The user's case is "Tab takes me from the list to the detail, to a button, to a link". That case is real for third-party views and should stay. What is not needed is that the operating system's focus moves for it. The field already acts as a combobox whose active option the host announces (`TextField::set_active_option`, `OpenedView::active_option`), which is the pattern for exactly this: focus stays, the active item moves.

The cost of the second model is the one-frame lag (a redraw per focus change, a stale key context in between), the `Option<&Window>` in every selection read, focus handles that must be withheld behind an overlay, two walks that must agree, focus that must be returned from three places, and a class of bugs like "Tab leaves a view's overlay" (fixed in round 93 by making the overlay's dialog a `FocusTrap`), which came from GPUI's Tab and the host's stop list being two authorities.

## Proposal

`Keyboard` gets a `current: usize` beside `active`. Tab and Shift+Tab are launcher bindings that move it among `Keyboard::stops()` (which already holds only the overlay's stops while one shows) and wrap to the field's own state at the ends. The focus stays in the search field for as long as a view shows.

- Arrows, page keys, Return and the slot keys act on the current stop, as they act on the active one now. A scroller stop takes the arrows as scroll steps; a link stop takes Return. Both are plain branches on `TabStop`, no key context.
- The renderer draws the current stop focused from the owner's state (`ActionableState::focused`, a ring on the scroller, the mark on a link), as it draws `selected`.
- Gone: focus handles of stops, `stop_focus`, `behind_overlay`, `shows_overlay`, `FocusedStop`, `content_focused`, `focused_stop`, `CONTENT_FOCUS`, `SCROLLER_FOCUS`, `ScrollStop`, the extra redraw in `view_frame`, the `window` parameter of the selection reads, the overlay's focus take and return for a view.
- Typing always reaches the field, since it never lost the focus.

What it loses:

- A click on a scroll area or a link no longer moves the focus there. The click can set `current` instead.
- Assistive technology sees the field focused with an active descendant, not the focused element itself. For buttons and links that is weaker than real focus if the accessibility tree does not carry "active descendant" for them; ADR 85 (accessibility is best effort) applies, but this is the point to check before deciding.
- The host's own windows (settings, console) keep real focus and GPUI's Tab; this is only for trees drawn in the launcher.

Alternative, smaller: keep real focus but make the launcher its only mover (handle `FocusNext`/`FocusPrev` itself over `Keyboard::stops()` and call `focus()` on the reported handle). That fixes the two-authorities problem and the overlay bug, and keeps the lag and the `Option<&Window>`.

## Effort and risk

Large. It changes the renderer's contract (`TreeOwner`, `FrameReport`), the launcher's key table and the spec's "Tab stops" section, and many tests in `view_session_tests.rs`, `keyboard_tests.rs` and `primitive/tests.rs`. Pixels: the focus ring and the link mark must draw from state. Check VoiceOver with a view that has a button and a link before and after.

## To assess

- Does VoiceOver follow an active descendant for a button or link inside the view, as it does for list options?
- Is real focus inside a view wanted for the planned `input` primitive (spec, "Planned after the conversion": "An `input` takes focus from the search field when Tab reaches it")? If an input needs real focus anyway, the question becomes whether only inputs take it.
- Should the host's confirmation dialog follow the same model, so `confirm.rs` loses its own focus handling?

Found by Fable in the review of 2026-11-29 (rendering).

## Also found by Opus

I saw the same two models from the data side (my todo
`01M8MJVMAQAF41K116Z3GBRYVV-keep-the-kits-stop-walk-in-the-keyboard-instead-of-a-second-tabstop.md`
removes the second walk `shows_overlay` either way). On the proposal I
lean the other way: do the smaller alternative first, and only then
decide about dropping real focus.

- The planned `input` primitive (spec, "Planned after the conversion")
  needs real focus for IME composition and text editing; GPUI routes
  `EntityInputHandler` input to the focused element. So real focus on a
  view's stops comes back with the first input, and the current-stop
  model would then run beside it for every other stop: two models
  again, in another shape.
- For assistive technology, a focused button or link is announced as
  such by VoiceOver; an active descendant that is not an option of a
  list relies on support I would not assume. The field-plus-active-option
  pattern fits a list (where it is used today), less a button row.
- The smaller alternative (the launcher handles `FocusNext`/`FocusPrev`
  over `Keyboard::stops()` and focuses the reported handle) already
  removes the class of bugs that comes from two authorities over Tab,
  such as Tab leaving a view's overlay, and keeps both points above.
  The `Option<&Window>` parameter could then go by storing the focused
  stop in `Keyboard` when the launcher moves it (and on a click via
  `pointed`), instead of asking the window: that is most of the lag and
  signature cost Fable lists, without giving up real focus.

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Effort: medium for the smaller step; the full current-stop model is large.
- Holds (82 lines of the focus names, 18 `Option<&Window>` signatures). The views: Fable drops real focus for a current stop; Opus does the smaller step first. Opus's view is stronger: the planned `input` primitive needs real focus for IME, and VoiceOver announces a focused button or link, which an active descendant may not.
- Do the smaller step: the launcher handles Tab over `Keyboard::stops()` and focuses the reported handle, and stores the focused stop in `Keyboard` so the `Option<&Window>` reads go. The Tab-in-overlay bug is already fixed apart from this step: a view's overlay dialog is a `FocusTrap` (`primitive/overlay.rs`), except where the `TreeOwner` moves Tab itself (`moves_tab_itself`, the host's confirmation). This step can drop that trap with the rest of the real-focus walk.
- With 01M8MJVMAQ (same `Keyboard`).
