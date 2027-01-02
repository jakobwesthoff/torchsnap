# 217. Let programs press keys and run entries over the control channel

Date: 2027-01-02

## Status

Accepted

Amends [74. Drive the running app over the control channel](0074-drive-the-running-app-over-the-control-channel.md)

## Context

Over the control channel another program can show the launcher, type a
search and read what the launcher shows (ADR 74). It can't act on any of it.
A test can find an entry but not run it, and nothing tells it what became of
an action.

With methods that act, a program can do more than look. It can run any
action that a gadget offers, including one that deletes something. So the
question is also whether the check of ADR 74, which serves only processes of
the same user, is still enough.

## Decision

**Three methods act in the open launcher.**

- `key` presses a key, such as `cmd-enter`, and it takes the same way as a press
  of the user. Escape, the slots (ADR 10) and a gadget's view therefore behave as
  they do for the user.
- `select` selects an entry of the result list, or the inline view above it
  (ADR 84).
- `run` runs one slot of an entry or of the inline view, and answers with
  what became of the action. It does not need the entry to be selected.

`select` and `run` name what they mean by the ids that `snapshot` reports.
They don't work in a gadget's view. There `key` does the job.

**They are there whenever the control channel is on, for the same user and
without a token.** The channel is off until the user turns it on. Whoever
turns it on accepts that every program of theirs can steer the launcher.
A program that can reach the socket runs as this user already and can start
commands without Torchsnap.

**What a program does counts as an action of the user.** A gadget can
therefore open a page or write to the clipboard for 30 seconds after a `run`
or a `key` (ADR 169). Without this, the host would refuse these calls, and an
action that needs them would fail.

**The question before a destructive action stays** (ADR 9). `run` opens it
and answers that it waits. `key` can answer it. The question protects the
user from a mistake. It is no protection against a program.

**`run` is not held back after a change.** For 400 ms after an entry changed,
the launcher drops a key press, as the press was meant for what stood there
before (ADR 7). `run` names its entry, so it can't mean another one. `key`
is held back like a press of the user.

**A result of `run` says what became of the action, an error that it did not
run or that nobody knows.** An action that ran and failed is a result with
the sentence of ADR 216. The launcher itself waits at most 15 seconds for an
action (ADR 107). `run` waits 20 seconds, so that it still gets the launcher's
answer. After that it answers with the error for a launcher that did not
answer in time.

## Consequences

- An action can still take effect after `run` gave up waiting, and also after
  the result says "The gadget is still working on it". A second try can then
  run it twice, although the same error is safe to repeat for the other
  methods.
- `key` answers only that the key was pressed. When it confirms a question,
  the program learns the outcome from what the launcher shows afterwards.
- If the control channel is ever on by default, the decision to do without a
  token has to be made anew.
