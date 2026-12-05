# Gadget Messaging

## Overview

Gadget messaging is the RPC channel between the host and a gadget's
backend handler. It runs *parallel* to the search pipeline: a search
query never travels through this path, and a custom message never
travels through the search path.

One caller exists: the settings page of a gadget sends the messages its
`stats` and `action` items name, with names starting with `settings_`
(ADR 0077). A pressed `[shortcuts]` entry has its own export,
`lifecycle.shortcut-pressed`, and does not use this channel.

End-to-end shape of a settings page message:

```
settings window
    │   GadgetsPort::message(id, method, payload)
    ▼
crates/torchsnap-app/src/adapters/gadgets.rs
    │   runtime::spawn_blocking, payload parsed to serde_json::Value
    ▼
GadgetHost::handle_message(source, method, payload, sink)
    │   match by gadget id (source)
    ▼
Gadget::handle_message(method, payload, sink)
    │
    ├── native impl  → may use the sink for streaming
    └── WasmGadgetBridge::handle_message  → discards the sink,
                                            calls WIT messaging::handle-message
```

The adapter runs the call on `spawn_blocking` because handlers may
issue `reqwest` HTTP calls that need a Tokio runtime context. It passes
a sink that refuses every send (`DiscardSink`), so a settings page
message gets one answer. A failure reaches the page as a `PortError`
with the `anyhow` chain as its detail.

## Host Routing

`GadgetHost::handle_message` (`gadget_host.rs`) walks the registered
`GadgetSlot`s and dispatches to the slot whose `gadget.id() == source`.
Unknown ids return `anyhow!("unknown gadget source: {source}")`.

The host does no payload validation. Both `payload` and the return
value are arbitrary `serde_json::Value`; meaning is opaque to the
host.

## Gadget Trait

`Gadget::handle_message` in `crates/torchsnap-core/src/gadgets/mod.rs`:

```rust
fn handle_message(
    &self,
    _method: &str,
    _payload: serde_json::Value,
    _sink: std::sync::Arc<dyn crate::sinks::MessageSink>,
) -> anyhow::Result<serde_json::Value> {
    anyhow::bail!("gadget does not handle custom messages")
}
```

The default rejects everything; gadgets opt in by overriding. The
`sink` (`MessageSink`, `crates/torchsnap-core/src/sinks.rs`) allows
pushing streamed updates; a send fails with `SinkClosed` once the
receiving side is gone (native gadgets only).

## WASM Bridge

`WasmGadgetBridge::handle_message` (`crates/torchsnap-core/src/wasm/bridge.rs`)
re-encodes the `serde_json::Value` payload as a JSON string, calls the
guest's `messaging::handle-message` export, and parses the JSON-string
response back to `Value`. The streaming `_sink` is intentionally
ignored.

Errors split into three categories with explicit identities in logs:

- **Gadget-reported**: inner `err(string)` arm of the WIT `result`.
- **Bridge-level**: wasmtime trap, payload serialization, malformed
  response JSON. Wrapped via `anyhow::Context`.
- **Disabled-gadget guard**: `handle_message()` called while the
  instance slot is empty. Logged via `log_dispatched_while_disabled`,
  returns an error.

### WIT contract

```wit
interface messaging {
  handle-message: func(method: string, payload: string)
      -> result<string, string>;
}
```

`payload` and the success arm are JSON-encoded strings, the same
convention as `settings::get`. The guest parses with
`serde_json::from_str` and serializes the response with
`serde_json::to_string`.

### Why no streaming for WASM

The WIT `messaging` interface is one call with one JSON answer. The
bridge drops the sink rather than forwarding it, so gadgets that
genuinely need streaming must stay native or wait for an additive
`messaging-stream` sub-interface.

## Rust SDK

`gadgets/gadget-sdk/src/messaging.rs` puts a typed `Messaging` trait
in front of the generated `MessagingGuest`:

```rust
pub trait Messaging {
    type Request: DeserializeOwned;

    fn handle(request: Self::Request) -> Result<serde_json::Value, String>;
}

impl<T: Messaging> MessagingGuest for T { /* decodes, calls handle, encodes */ }
```

`Request` is deserialized from `{"method": <method>, "payload":
<payload>}`. An enum with
`#[serde(tag = "method", content = "payload")]` maps each method name
to a variant and the payload to the variant's fields. Methods without
arguments are unit variants. Unit variants reject any payload but a
missing one or `null`, while the host sends `{}` for methods
without arguments. `decode_request` therefore decodes an empty object
as given first, so struct variants such as `ClearAll {}` keep
working, and only when that fails decodes again without the payload.

An unknown method, a payload that does not fit its variant, or a
payload that is not JSON becomes an `Err` before gadget code runs.
The value `handle` returns is serialized as the response, and
`Err(string)` fails the call. `decode_request` is public so gadget
tests can check their request enum against the payloads the host
sends.

A gadget can still implement `MessagingGuest` by hand. It is exported
from the crate root, not from the prelude, and a type cannot
implement both `Messaging` and `MessagingGuest`. For such an impl the
module keeps two JSON helpers, also outside the prelude:

```rust
pub fn parse_payload<T: DeserializeOwned>(payload: &str) -> Result<T, String>
pub fn to_response<T: Serialize>(value: &T) -> Result<String, String>
```

Gadgets that don't expose RPC implement the noop stub via
`impl_noop_messaging!(MyGadget)`. The stub returns
`Err(format!("gadget does not handle messages: {method}"))` so
misrouted calls still surface in logs.

### Gadget-side example

From the SDK's `messaging` module documentation
(`gadgets/gadget-sdk/src/messaging.rs`):

```rust
#[derive(Deserialize)]
#[serde(tag = "method", content = "payload", rename_all = "snake_case")]
enum Request {
    SettingsStats,
    SettingsClearHistory,
}

impl Messaging for Calculator {
    type Request = Request;

    fn handle(request: Request) -> Result<serde_json::Value, String> {
        match request {
            Request::SettingsStats => { /* {"rows": [...]} */ }
            Request::SettingsClearHistory => { /* {} */ }
        }
    }
}
```

`gadgets/template/src/lib.rs` has a complete example: its settings page
declares a statistics block fed by `settings_stats`.

## Long-lived subscriptions (native only)

The native clipboard gadget keeps the sink of its `"search"` message as
`ActiveQuery` (`crates/torchsnap-core/src/gadgets/clipboard/storage.rs`).
When clipboard contents change, the gadget re-runs the stored query and
pushes results through the stored sink, so one sink covers a session of
result updates. This pattern depends on holding a `MessageSink` across
async events and is therefore not available to WASM gadgets.

## Control Channel (out of scope)

The Unix-domain `control.sock` JSON-RPC server in
`crates/torchsnap-core/src/control/` is unrelated to gadget messaging.
It exists for external automation and answers every method through a
`ControlHost` that the embedding program implements
(`crates/torchsnap-core/src/control/host.rs`).
