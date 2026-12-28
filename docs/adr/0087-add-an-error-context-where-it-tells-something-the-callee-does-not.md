# 87. Add an error context where it tells something the callee does not

Date: 2026-12-27

## Status

Accepted

Amends [41. Errors: thiserror at crate boundaries, anyhow with context inside](0041-errors-thiserror-at-crate-boundaries-anyhow-with-context-inside.md)

## Context

ADR 41 asks for `.context("...")` before every `?`, so that a log line
names the step that failed. Nothing checks it. Where the called function
already names the step, a context at the call site makes the chain say the
same thing twice.

## Decision

A `?` on an error from another crate, the standard library or the
operating system gets a `.context("...")` that names the step. A `?` on a
function of our own code gets one only when the caller knows something the
callee does not, such as which file or which gadget. The chain in the log
names each step once.

The form of a context stays: an imperative phrase in the present tense
that completes "while attempting to ...".

## Consequences

Whether a `?` on our own function needs a context is a judgement. A
function whose errors do not name its step can slip through.
