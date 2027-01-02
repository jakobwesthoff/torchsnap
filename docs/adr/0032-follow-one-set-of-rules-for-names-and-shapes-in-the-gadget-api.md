# 32. Follow one set of rules for names and shapes in the gadget API

Date: 2026-04-08

## Status

Accepted

## Context

A gadget and Torchsnap talk to each other through the gadget API. It is
written in WIT, the interface language of WebAssembly components: functions
with their parameters, and the types of the values that go across. The files
are in `gadgets/gadget-sdk/wit/`. The other half of what a gadget author
writes against is the manifest, the file `manifest.toml` that describes the
gadget.

Both grow with each new feature. Without common rules each part gets its own
habits, and an author has to look up every time in which unit a duration is
or what a permission is called.

The shape of a type matters for another reason. Wasmtime, the library that
runs the gadgets, compares types exactly when it loads one. A new field in a
record or a new case in a list of cases already keeps a gadget from loading
that was built before. So a type that may grow needs a place for that from
the start.

## Decision

Every part of the gadget API and of the manifest follows the same rules.

**Names**

- A number carries its unit in its name, such as `duration-ms`, `size-bytes`
  or `max-body-bytes`. Only a number without a unit to name has none, such
  as an `offset` in a file or the `width` of a picture.
- A permission that opens an interface has its name, such as `http` or
  `dark-mode`. The database is the exception. Its interface is
  `sql-storage`, and its table in the manifest is `[storage.sql]`.
- Ids that an author chooses for shortcuts, for items of the settings page
  and for views use lowercase letters, digits and hyphens between them.

**Calls**

- A call for a search, for events of the gadget or for the figures on its
  settings page takes one record, such as `query-request`, and not a row of
  parameters. A record can have a place for later additions, as described
  below. The calls of an open view also take the id of that view, and
  `ui.update` has its events and state as parameters of their own.
- Each kind of work that runs in the background has an interface of its own,
  with its own types. `http`, for example, has `start` and `take`: one
  begins a request, and the other reads its result later (ADR 108). They are
  not in one common interface, so a gadget imports, and needs a permission
  for, only what it uses.
- A gadget has to offer only the interface `lifecycle`, with `enable` and
  `disable`. The others, such as `query` for searches or `ui` for views, are
  optional, and the host leaves out the calls that a gadget has no function
  for. So a new interface does not keep older gadgets from loading.

**Errors**

- Every error type of a service of the host ends in the case
  `other(string)`. When the host learns a new way to fail, it has a case to
  put it in. A new case would break every gadget that handles all cases one
  by one.
- Each other case is one kind of failure, such as `not-downloaded` for a
  file that is still in iCloud. So a gadget can tell them apart without
  reading the text of an error.

**Places to grow**

- The content that a gadget draws crosses as JSON text and not as WIT types
  (ADR 128), so new elements do not change the WIT.
- The lists of events, effects and subscriptions each have a case
  `extension`, which holds a kind as text and its arguments. Something new
  can travel in it after version 1.0. When a gadget sends one that the host
  does not know, the host drops it and keeps the rest. A gadget gets one
  only when it has asked for it.
- From 1.0 on, a record that may grow ends in a list of named properties.
  Until then it has none, and new data gets a typed field. This is possible
  because every minor version before 1.0 refuses older gadgets anyway
  (ADR 63).
- A list of cases without such a place is closed: a new case breaks every
  gadget that was built before. That suits a list that stays as it is, such
  as the levels of a log record.

**In the SDK**

The SDK for Rust wraps the code that is generated from the WIT. Each service
is a module with types of its own, and its errors and results can get new
cases and fields without breaking a gadget. An author who uses a generated
type would have to follow every change of the WIT. So those types are hidden
from the documentation, and a test fails when a public item of the SDK names
one.

## Consequences

- Whoever adds to the API applies these rules. Only two of them have a test
  for the WIT and the SDK: `other(string)`, in
  `crates/torchsnap-gadget-host/tests/api_compatibility/lint.rs`, and the
  hidden types.
- Some lists that may still grow are closed today, such as the kinds in
  `launchables`, the actions of `system-actions` and the clipboard formats.
  How they can grow later is not decided. The question is open in
  `01MB3X8ZKXF22PTHM2J9RS6BBV-decide-how-the-gadget-api-can-grow-without-breaking-gadgets-that-do-not.md`.
