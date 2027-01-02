# 103. Errors: thiserror at crate boundaries, anyhow with context inside

Date: 2026-11-16

## Status

Accepted

## Context

When something fails in Torchsnap, two readers need to know why. The user
reads a sentence in a window. A developer reads the log and wants the whole
way down: which step failed, and what the operating system said to it.

Sometimes the code itself has to know as well. An update, for example,
treats a download that is too large differently from one that it could not
reach.

The way down and the kind of the error get lost as soon as a function turns
an error into text, for example with `anyhow!("...: {e}")`. The text can
still be shown, but a window can't choose its own words any more.

## Decision

**An error stays a value until somebody shows it.** An error that causes
another one is kept inside it as its `#[source]`. So each error is the top
of a chain that leads down to the first cause.

One error hides its cause on purpose. When a gadget crashes, the error of
Wasmtime, the library that runs its code, begins with a backtrace of several
lines. The launcher shows one line. So `GuestCallFailed` gives out the whole
error only through its method `cause()`, and a printed chain ends before it.

**Errors that leave a crate have a type made with `thiserror`.** A caller
can tell its variants apart. `PlatformError`, for example, has one for a
folder that is not writable. `Display` of such a type says what failed, in
lower case and without a final period. It leaves the source out, as the
source prints itself. When several places build the same error, the type
gets a constructor for it, and not a closure or a helper beside it.

**Inside a crate, functions return `anyhow::Result`**, which takes any
error. The function at the border of the crate turns it into the type of the
crate, once.

**A `.context("...")` names the step that failed.** It completes the
sentence "while attempting to ...", such as "read the manifest". A `?` on an
error from another crate, the standard library or the operating system gets
one. A `?` on a function of our own code gets one only when the caller knows
something that the function does not, such as which file. Otherwise the log
would name the same step twice.

**The place that shows an error makes the text.** The user gets a sentence
from the view, or from a method such as `sentence()` beside the type. A log
line has the whole chain. A model that keeps an error for its view holds it
as a `SharedError`, so the view can still decide.

**A gadget gets a short text and never our chain.** What it reads is the top
message of the error. The whole chain goes to the log.

**An error that is not returned is logged**, as a warning when the user sees
a difference, otherwise at the level `debug`. Lints of Clippy refuse the
usual ways to drop an error without a word. A result whose failure is
harmless goes through `best_effort::discard`, with the reason.

## Consequences

- `{}` shows only the top of a chain. A log line needs `{:#}` for an
  `anyhow::Error` and `Chain` for any other error.
- An error that holds its cause can't be compared with `==`. A test matches
  the variant, or looks for a cause with `find_source`.
- Two `SharedError`s are equal only when they are copies of the same
  failure. A view can use this to see whether it has to draw again.
- The lints don't see every dropped error, and nothing checks whether a `?`
  has the context it needs. That is left to the review.
- `docs/development.md` has the names for error types and their variants.
