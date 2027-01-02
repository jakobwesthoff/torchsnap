# 143. End every call the user starts in one place and call its failure fail

Date: 2027-01-02

## Status

Accepted

Amends [6. Dispatch entry actions through gadget commands in fixed slots](0006-dispatch-entry-actions-through-gadget-commands-in-fixed-slots.md)

Amends [15. Settings pages are data, gadget settings are declared in the manifest and a gadget's view can stand on its page](0015-settings-pages-are-data-gadget-settings-are-declared-in-the-manifest-and-a-gadget-s-view-can-stand-on-its-page.md)

Amends [26. Version the gadget API in lockstep, declare it in the manifest and evolve the interfaces additively in two packages](0026-version-the-gadget-api-in-lockstep-declare-it-in-the-manifest-and-evolve-the-interfaces-additively-in-two-packages.md)

Amends [39. Cross threads through a main-thread queue, reach core through one port per model and run blocking calls on core's pools](0039-cross-threads-through-a-main-thread-queue-reach-core-through-one-port-per-model-and-run-blocking-calls-on-core-s-pools.md)

Amends [44. Run a gadget's calls on a lane and its async work in tasks](0044-run-a-gadget-s-calls-on-a-lane-and-its-async-work-in-tasks.md)

Amends [107. A settings action reports only a failure](0107-a-settings-action-reports-only-a-failure.md)

Amends [137. Judge effects in one place and answer the launcher with a type](0137-judge-effects-in-one-place-and-answer-the-launcher-with-a-type.md)

## Context

The user starts a gadget's code in three ways: with an action of a row or of
the inline view, with a global shortcut, and with an action of a settings page.
Each way had an end of its own that read the gadget's effects. So each had its
own idea of what a failure is, and who wrote it to the log differed. A failed
action stood in the log as an entry that had run. When a
shortcut's gadget answered with a text, the host dropped it and the log did not
say what it was.

The effect for that text was called `show-message`. Wherever the host shows it,
it shows an error, and for an action it has been the failure since ADR 107 and
ADR 137. The name did not say so, and the gadget template used it for a
greeting.

The ports for gadgets and for the developer console moved their work to another
thread themselves and returned futures. Other ports blocked their
caller, and the model ran them on a `BlockingPool`.

## Decision

### One end for the calls of the user

`EffectHandler::finish` in `torchsnap-gadget-host` ends every call the user
started. It asks the table `Effect::allowed_from` which effects the call may ask
for, carries out what the host does itself, such as opening Settings, and
answers with an `ActionAnswer`: keep open, dismiss, open a view, or nothing ran,
because the entry is gone or its slot is empty.

- **A failure is the `Err`.** That holds for a call that failed and for a
  gadget that answered with `fail`. `ActionAnswer` has no case for it.
- **The host records the failure**, as one warning with what the user asked for
  and the reason, and without the query part of a URL. A caller shows the
  failure and does not record it again. What only the caller can know, such as
  a job of the pool that was lost, the caller records.
- A shortcut honours `fail`. No launcher is open then, so the text goes to the
  log.
- The host reads the effects of a settings action too, in place of the bridge
  to the gadget.

A text of `fail` that reaches a window after the user can no longer see it is
recorded with its text by the code that drops it.

### The effect is called `fail`

The effect `show-message` is now `fail`, and `Cmd::show_message` is
`Cmd::fail`. It means that what the call was for did not work, and why. No alias
keeps the old name, and no effect reports a success: an action that worked
shows it in what it changed. The gadget API moves from 0.19 to 0.20.

### Port calls block

A port call that takes its time blocks its caller. The model or service that
makes the call runs it on a `BlockingPool`, usually the one `AppPool::of` hands
out. An adapter does not move such a call to another thread. The exception is
`ShortcutsPort::trigger`, as nobody waits for it.

Dropping the task of a pool job cancels the job while it waits for a thread. A
load of a page is kept in a field and goes with its page. Work the user asked
for is awaited in a detached task, so it also runs when its window closes
first.

## Consequences

- A failed action, shortcut or settings action is in the log once, with its
  reason, also when its window has closed.
- Gadgets built for 0.19 do not load until they are built again, and their
  authors rename the call.
- A gadget's action on a settings page has ten seconds, the wait for a thread
  included. An action no thread has taken by then is cancelled.
- A test gives a model a fake port that answers directly, and a pool that runs,
  holds back or loses the job.
