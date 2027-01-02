# torchsnap-control

The control server: a JSON-RPC 2.0 server on a Unix socket that an outside
process uses to drive a running Torchsnap. Requests and responses are one
JSON object per line.

## How it works

The server knows nothing about windows. Every method is answered through
`host::ControlHost`, a trait the embedding program implements over its windows
(`torchsnap-app` does). A handler per method sits in `handlers/`: `show`,
`hide`, `toggle`, `dismiss`, `query`, `key`, `select`, `run`, `status`,
`windows`, `info`, `snapshot`, `view.trace`, `window.open`, `window.close`,
`window.snapshot` and `window.screenshot`. `handler::HandlerRegistry` maps a
method name to its handler. The app adds methods of its own on top, such as
`update.check`, which reach it through `ControlHost::command`.

The setting `control_channel.enabled` switches the server on and off.
`start_control_server_reactor` watches that setting and starts or stops the
server while the app runs. On a target without Unix sockets the server is
the stub in `unsupported`.

`snapshot` holds the data a `snapshot` call returns: the launcher's query,
its entries and the view it shows.

## Getting started

1. Implement `ControlHost` over the windows. `socket_path` says where the
   server listens, and the other methods answer the handlers.

   ```rust
   impl ControlHost for GpuiControl {
       // ...
   }
   ```

2. Start the reactor with the host, the settings notifier and the store.
   The returned handle stops the server at quit.

   ```rust
   let control =
       control::start_control_server_reactor(Arc::new(control_host), &notifier, &settings);
   ```

3. Add a method by writing a `Handler` and registering it in
   `handlers::register_all`.

   ```rust
   registry.register("status", status::StatusHandler);
   ```
