---
title: "Fix three clipboard gadget comments that contradict the code"
kind: refactor
component: gadgets
impact: low
---
# Fix three clipboard gadget comments that contradict the code

Three places in the clipboard gadget describe behavior the code does not
have. Two are stale comments; the third is a field whose documented meaning
is not what the code does. Each is fixed by aligning the comment with the
code, or the code with the documented meaning.

## Problem

Three places where comments describe behavior the code does not have:

1. **Format-priority comment contradicts the priority list.**
   `crates/torchsnap-builtin-gadgets/src/clipboard/storage.rs`, the doc comment of `primary_format_from_csv`:
   ```rust
   /// Priority: image > files > text. Returns "text" as default.
   fn primary_format_from_csv(csv: Option<&str>) -> &'static str {
       const PRIORITY: &[&str] = &["files", "image", "html", "rtf", "text"];
   ```
   The doc says image outranks files; the code puts files first
   (and also handles html/rtf, which the doc omits). Whichever is
   intended, one of the two is wrong. Note that `display_text`
   (`crates/torchsnap-builtin-gadgets/src/clipboard/formats.rs`) also
   prioritizes files over image, so the *comment* is most likely the stale
   side.

2. **Reference to a nonexistent rationale.**
   `crates/torchsnap-builtin-gadgets/src/clipboard/formats.rs`, the `ContentFormat::Other(_)` arm of `read_format`:
   ```rust
   // Intentionally not capturing unknown formats — see
   // module-level comment for rationale.
   ContentFormat::Other(_) => None,
   ```
   The module-level comment at the top of `formats.rs` lists supported
   formats but contains no rationale for skipping unknown ones.
   Either add the rationale there or state it inline.

3. **`app_shutting_down` is set for plain disable too.** The field
   doc says "Flipped to true during app teardown. The watcher thread
   checks this to know when to exit entirely (vs. just
   stopping the watcher because `enabled` was toggled off)"
   (`WatcherLifecycle` in `crates/torchsnap-builtin-gadgets/src/clipboard/mod.rs`). But `disable()`
   sets it unconditionally for both cases, and
   `enable()` has to reset it. No behavioral
   difference today because the only consumer checks `!running || app_shutting_down`
   (`on_clipboard_change` in `crates/torchsnap-builtin-gadgets/src/clipboard/watcher.rs`), which makes the flag redundant as implemented.
   Since 2026-12-03 the retention cleanup is a host job on `RecurringWork`
   (`retention: Option<RecurringRun>` in `WatcherLifecycle`), so the lifecycle
   thread that used to read the flag is gone.
   Either give the flag its documented meaning (set only from the app-exit
   path) or remove it and use `running` alone.

## Suggested fix

Align each comment with the code (or vice versa) as described
above. Item 3 can shrink state: dropping `app_shutting_down`
simplifies `WatcherLifecycle` to `running` +
`watcher_shutdown`. If the flag keeps its documented meaning, the
app-exit path to set it from is `Gadget::begin_shutdown`, a default
method of the `Gadget` trait in
`crates/torchsnap-gadget-services/src/host_api/gadget_contract.rs` ("The app is quitting: stop
taking new work"); the clipboard gadget does not override it yet.

All three were still as described at base `58eff3b4` on 2026-11-20;
R3 does not touch the clipboard gadget. Items 1 and 2 were rechecked at HEAD
on 2026-12-05 (`primary_format_from_csv` at `storage.rs` around line 687, the `Other` arm in `formats.rs` around line 166, `app_shutting_down` at `mod.rs` lines 95, 418 and 440, `watcher.rs` line 50), and item 3 on 2026-12-03 (`6f7705cd` changed only item 3's surroundings).
