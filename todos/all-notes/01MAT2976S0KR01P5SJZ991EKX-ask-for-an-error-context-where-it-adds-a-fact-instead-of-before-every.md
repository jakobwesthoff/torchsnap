---
title: "Ask for an error context where it adds a fact instead of before every `?`"
kind: docs
component: project
status: needs-discussion
origin: review
tags: [cleanup, error-handling]
---
# Ask for an error context where it adds a fact instead of before every `?`

From the cleanup review of 2026-12-26, found by one reviewer. ADR 0041 wants a `.context("...")` before every `?`. Nothing checks it, and the code does not follow it, often for a good reason. The examples below are read in the code. The count is a rough script.

## Changes a decision

ADR 0041 (Errors: thiserror at crate boundaries, anyhow with context inside), second bullet of the decision, and the sentence on it in `docs/development.md`, "Errors". The maintainer's global guidelines have the same rule. Only the maintainer can change it there, and as long as it says "every", agents will follow that one.

- **What it says.** "Inside an implementation, functions return `anyhow::Result` and put `.context("...")` before every `?`."
- **What it wanted.** A log line that names the step that failed.
- **What it costs today.** Of 456 `?` in functions with an `anyhow` result outside tests, about 150 have no context close by. A reviewer cannot tell a mistake from a good reason. These are right as they are, since the callee names the step:
  - `check_rule_locations(..)?` in `crates/torchsnap-gadget-services/src/caps/command.rs`, whose errors name the rule and the field
  - `find_dispatch_target(..)?` in `crates/torchsnap-gadget-host/src/lib.rs`
  - `self.state()?.clear_all()?` in the clipboard gadget; its tests check that the chain already starts with "clear the clipboard history"
  - `self.undo_if_cut(&instance)?` in `crates/torchsnap-gadget-runtime/src/bridge.rs`
- **Why change it.** Followed to the letter, the chain in the log says the same thing twice.
- **What would be lost.** "Every" needs no judgement.
- **The amending ADR would say**, in place of "put `.context("...")` before every `?`":

  > A `?` on an error from another crate, the standard library or the operating system gets a `.context("...")` that names the step. A `?` on a function of our own code gets one only when the caller knows something the callee does not, such as which file or which gadget. The chain in the log names each step once.

  The form of a context stays: an imperative phrase in the present tense that completes "while attempting to ...".

## To decide

1. The text above. I recommend it. No code has to change.
2. Keep "every" and add the missing contexts. That is about 150 places, and many would repeat their callee.

Whether some of the 150 are foreign errors without a context was not looked at. With the new text they are plain mistakes, to be fixed when somebody touches the code.

Effort: small.
