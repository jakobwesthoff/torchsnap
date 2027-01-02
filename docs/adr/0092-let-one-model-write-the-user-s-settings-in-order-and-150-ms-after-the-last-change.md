# 92. Let one model write the user's settings, in order and 150 ms after the last change

Date: 2026-11-17

## Status

Accepted

## Context

When the user changes a setting in a window, three things have to happen.
The window shows the new value, the settings store takes it over and saves
it to `settings.json`, and the store announces the change to the rest of
Torchsnap (ADR 3).

A slider that the user drags changes its value many times a second. Saving
each step would write the whole file each time, and a gadget would hear of
values the user only passed on the way. But the slider itself has to follow
the mouse at once.

Saves also must not get in each other's way. Several parts of Torchsnap save
settings, for example the updater, which notes when it last looked for an
update.

## Decision

**Windows change settings only through `SettingsModel`.** It has a copy of
all settings in memory. A change goes into this copy first, so every window
shows it at once. The store gets it a little later.

**The model writes 150 ms after the last change.** Each further change
starts the wait again. What was changed in between is written together, and
of each setting only its latest value. When a window closes or Torchsnap
quits, the model does not wait and writes at once.

**One write runs at a time.** It puts all values into the store, saves the
file once and then announces each setting. The next write starts when this
one has ended. Other parts of Torchsnap write their own settings directly to
the store. The store lets only one save run at a time, so a file is never
replaced by an older state.

**The model recognises its own announcements by a tag.** The store
announces a change to everybody, so the model also hears of its own writes.
It must not take such an echo for a change from elsewhere, or an older value
could replace the one the user has just picked. The value does not tell the
two apart, as somebody else can write the same value. So each write has a
tag of its own, and the store sends it along.

**A failed save loses nothing while Torchsnap runs.** The new values stay in
the model and in the store, and the windows show that saving failed until a
later write of the model succeeds. The next change, the Retry button and
quitting each try again. Every save writes all settings, so one that
succeeds also brings the earlier values into the file.

**A write that got lost is compared with the store before it is sent
again.** A write runs on another thread and can end there without an answer,
for example through a panic. The model then does not know whether the store
has the values. It sends them again with the next write, but only while the
store holds what it held before the lost one, or the value itself. Any other
value came from elsewhere in the meantime and stays.

The switch that turns a gadget on or off is a setting too, `enabled.<id>`.
Settings has no other way to switch a gadget. It writes this setting through
the model like any other.

## Consequences

- A gadget hears of a quick series of changes to one setting once, with the
  last value, about 150 ms after the last change.
- When Torchsnap crashes, a change from the last 150 ms is lost.
- Quitting waits for the last write on the main thread. GPUI, the UI
  framework, would stop a write in the background after 200 ms.
- The comparison with the store does not see everything. A write from
  elsewhere that restores the old value, or that falls into the moment
  between the comparison and the write, is overwritten. The comment at the
  top of `models/settings.rs` in the app has the details.
