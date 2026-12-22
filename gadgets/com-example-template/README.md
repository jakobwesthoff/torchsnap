# com-example-template

The starting point for a new gadget. It is a working gadget that shows
the parts of the authoring API in one file: a `Gadget` impl, a catalog
entry, a query behind the `tpl:` prefix, actions, settings, a settings
page, SQL storage, a timer and tests.

## Starting a new gadget

The template is a crate of its own. Outside the Torchsnap repository it
takes the SDK by git, at the tag of the Torchsnap release the gadget is
built for.

1. Install the WebAssembly target and the packaging tool, from the same
   tag as the SDK.

   ```sh
   rustup target add wasm32-wasip2
   cargo install --git https://github.com/jakobwesthoff/torchsnap --tag v0.17.0 torchsnap-gadget-tool
   ```

2. Copy this directory to a place of your own, such as `~/src/quotes/`.
3. In both SDK lines of `Cargo.toml`, replace `path = "../gadget-sdk"`
   with the git source that the comment above them names:

   ```toml
   torchsnap-gadget-sdk = { git = "https://github.com/jakobwesthoff/torchsnap", tag = "v0.17.0" }
   ```

4. In `manifest.toml`, set `[gadget] id`, `name`, `description` and
   `wasm`. In `Cargo.toml`, set `package.name`. The `wasm` file is the
   package name with `-` turned into `_`, such as `quotes_gadget.wasm`
   for `quotes-gadget`.
5. Change `PREFIXES` in `src/lib.rs`, which claims `tpl:` here.
6. Test and build it in its directory.

   ```sh
   cargo test --target host-tuple
   cargo torchsnap bundle
   ```

`.cargo/config.toml` makes `wasm32-wasip2` the default target and holds
the release profile, so the tests name the host target. `cargo torchsnap
bundle` builds the gadget and writes `<dir>.torchsnap` next to the
directory. `cargo torchsnap build` only builds it. Open the archive in
Torchsnap to install the gadget, and restart Torchsnap to load it.

To build for another Torchsnap release, change the tag in both SDK
lines and install the tool from that tag.

## Inside the Torchsnap repository

The template is a member of the `gadgets/` workspace and takes the SDK
by path, so it builds against the SDK it sits next to.

```sh
just build-gadget com-example-template
just test-gadget com-example-template
```

A debug build of the app loads the gadgets under `gadgets/` without
listing them in `gadgets/bundled.toml`. Only the ids in that file ship in
the app. A new gadget inside the repository starts from the template:

1. Copy `gadgets/com-example-template/` to `gadgets/<your-id>/`.
2. In `manifest.toml`, set `[gadget] id`, `name`, `description` and
   `wasm` (the file the build copies the component to, such as
   `mygadget_gadget.wasm`). In `Cargo.toml`, set `package.name` (such
   as `mygadget-gadget`).
3. Change `PREFIXES` in `src/lib.rs`. The template claims `tpl:`, and
   once it is built (`just build-gadgets` and `just test` build every
   gadget) it loads in a debug build too.
4. Add `<your-id>` to the `members` list of `gadgets/Cargo.toml`.
5. Run `just build-gadget <your-id>`.
6. Start the debug app with `just start`, or quit and start it again
   when it runs. The app reads the gadgets when it starts and loads a
   new build only at the next start. A gadget it has not seen before is
   switched on.

In `gadgets/` the directory `gadgets/<your-id>/` wins over
`gadgets/<your-id>.torchsnap`, so the app loads what the last
`just build-gadget` wrote, even when an older archive of the gadget
lies beside it.

## What it uses

- Entry point: `src/lib.rs`. `impl Gadget for TemplatePlugin` holds
  `start`, `update`, `query`, `catalog` and `stats`, and
  `define_gadget!(TemplatePlugin)` exports it.
- Permission: `[permissions.opener]` for `https` URLs.
- Host APIs: `settings`, `sql_storage`, `opener` and logging.
- `manifest.toml` also declares a `[storage.sql]` migration and a
  settings page. The `heartbeat` and `trim-log` timers are in `subscriptions`.
- Tests: `src/tests.rs`, run on the host target through the SDK's
  `testing` feature.
