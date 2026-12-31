# 7. Use keyboard-first interaction model with frecency ranking

Date: 2026-03-25

## Status

Accepted

Amended by [56. Run a gadget's periodic work from its timer subscriptions on one service that spreads all recurring work over the wall clock](0056-run-a-gadget-s-periodic-work-from-its-timer-subscriptions-on-one-service-that-spreads-all-recurring-work-over-the-wall-clock.md): the frecency store deletes events older than 90 days every 30 minutes, not only at start.

Amended by [34. Bind every key from key tables with a column per system and draw shown keys from them](0034-bind-every-key-from-key-tables-with-a-column-per-system-and-draw-shown-keys-from-them.md): keys stand in tables with a column for macOS and one for Linux, and the pointer selects a row only when it moved to another one.

## Context

The launcher's interaction model shapes every user-facing feature. Query
lifecycle, input handling and result ranking depend on each other, so they
are settled together. Power users want no friction and new users need to
learn how the launcher works. Mouse and keyboard should both work without
either feeling like an afterthought. A fixed ranking is predictable but does
not adapt to what the user picks.

## Decision

**The query resets on every show.** Dismissing the launcher clears the
query, the selection and the error line, whether or not the user acted. The
launcher keeps no query between shows and offers no history recall.

**Keyboard first.** Every action is reachable by keyboard alone. The mouse
selects and runs rows and scrolls, and is never required. A result under a
stationary pointer is not selected by it: the result list follows the pointer
only when it moved to another row, and a key press that moved the selection
stays in force until the pointer moves (`HoverGate` in
`launcher/results.rs`).

**Frecency ranks the results.** Every selection of a result records a
timestamped event for the gadget and the item (`FrecencyStore` in
`torchsnap_gadget_services::host_api`, stored in SQLite). A score is computed from these
events with Firefox-style bucketed decay weights, so recent and frequent
picks count more, and the gadget host adds it to each gadget's entries
(`apply_scores`). The store keeps at most 30 events per item and deletes
events older than 90 days on startup and in an age sweep every 30 minutes
on the recurring-work service (ADR 56).

**Motion is minimal and respects Reduce motion.** The launcher fades in and
out (ADR 2), and `motion::duration` turns every duration to zero while
Reduce motion is on.

**Principles.** Speed over features. Keyboard first. Minimal chrome, so the
launcher feels like part of the operating system. Progressive disclosure:
simple by default, power through exploration. Consistent behaviour across
gadgets: Enter runs the primary action (ADR 6), the arrows navigate and
Escape steps back or dismisses (ADR 5).

## Consequences

Frecency needs persistent storage of the user's selections and a scoring
algorithm, which a fixed ranking does not. Resetting the query on show leaves
no way to resume where the user left off: the launcher is for quick lookups.
Every new feature is audited for keyboard reachability.
