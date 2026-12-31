# 41. Errors: thiserror at crate boundaries, anyhow with context inside

Date: 2026-11-16

## Status

Accepted

Amended by [87. Add an error context where it tells something the callee does not](0087-add-an-error-context-where-it-tells-something-the-callee-does-not.md): a context is added only where it tells something the called function does not.

Amended by [123. Run every gadget as a WASM component](0123-run-every-gadget-as-a-wasm-component.md): no gadget is registered from code, so there is no failed registration to record.

## Context

The four crates of the host handled errors in several ways at once.
`torchsnap-platform` reported every failure as
`PlatformError::Failed { operation, message: String }`, so the OS error
behind it survived only as text. The update errors of `torchsnap-updates`
had hand-written `Display` and `Error` impls and `String` details, and
two of them used the update window's sentences as their `Display`. The
capability errors used `thiserror` with `String` payloads. Many `?` in
`anyhow` code carried no context, and many places turned a cause into
text with `anyhow!("...: {e}")`. Some functions built errors in local
closures or in helpers that convert an error to a `String`. A few errors
were dropped without a log line, and a failing built-in gadget
registration panicked the start.

Callers do branch on some errors. The app tells a folder it may not
write from a failed swap by matching `PlatformError`. The
update engine treats an oversized download differently from an
unreachable one. The WASM bridge maps each capability error to its WIT
variant.

## Decision

Structured errors beat text. The error value travels to the point where
text is made, and a cause is never flattened into a `String` on the way.

- Errors that cross a crate boundary are enums or structs deriving
  `thiserror::Error`. Every fallible method of a `torchsnap-platform`
  trait returns `PlatformError`. Every port trait that the app implements
  has its own error type, such as `SystemServices`
  (`torchsnap_gadget_services::host_api`) and `SettingsStore::save`
  (`torchsnap_base::settings`).
- Inside an implementation, functions return `anyhow::Result` and put
  `.context("...")` before every `?`. A context is an imperative phrase
  in the present tense that completes "while attempting to ...", such as
  "read the manifest". The implementation converts to the boundary type
  once, in the boundary method.
- A cause is the `#[source]` of the error that wraps it. Where it comes
  from another crate or from `anyhow`, the field is a boxed
  `dyn Error + Send + Sync`.
- `Display` starts lowercase, has no final period, says what failed and
  does not print its source. Sentences for users are made by the view or
  by a `sentence()` method, not by `Display`.
- Log lines and copied details carry the whole chain: `{:#}` for
  `anyhow::Error`, `torchsnap_base::error::Chain` for other errors.
- State that views keep holds the real error as `SharedError`, a newtype
  over `Arc<anyhow::Error>` that compares by identity. The view renders
  it when it draws.
- Manifest validators return typed errors that carry where in the
  manifest the problem is. The located error is the root of the chain
  and its `Display` keeps the whole message, because a load failure
  shows the root cause's first line.
- Strings that WIT carries to or from a gadget stay strings. A guest
  sees the outer message of the cause, never the host's chain.
- No local closure and no ad-hoc helper builds an error. A constructor
  on the error type is the place for a recurring shape.
- An error that is not returned is logged with its chain: `warn` where
  its loss changes what the user sees, `debug` for best-effort cleanup.
- A built-in gadget whose registration fails is logged and recorded as a
  load failure, like a WASM gadget that fails to load.
- `clippy::let_underscore_must_use`, `clippy::map_err_ignore` and
  `clippy::unused_result_ok` are denied in the workspace's crates. An intended
  site carries `#[expect(..., reason = "...")]`.

## Consequences

- `PlatformError` and the update errors are no longer `Clone` or
  `PartialEq`. Tests match variants and look for a cause with
  `find_source` instead of comparing errors. The platform fake builds a
  new error for each failing call.
- A typed error's `{}` shows only its own message, so every log or view
  that should show the cause uses `{:#}` or `Chain`.
- `SharedError` equality is by identity: two clones of one failure are
  equal, two failures never are.
- Log lines name the step that failed, which makes some lines longer
  than before.
- The three lints do not see every drop, for example an `Option`
  discarded into a binding. A reviewer checks those by eye.
- `torchsnap-platform` depends on `anyhow` and `thiserror`.
- The gadget SDK keeps `String` errors, which the WIT interface
  prescribes.
