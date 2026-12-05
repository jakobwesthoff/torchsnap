# template

The starting point for a new gadget. It is a working gadget that shows
the parts of the authoring API in one file: a `Gadget` impl, a catalog
entry, a query behind the `tpl:` prefix, actions, settings, a settings
page, SQL storage, a timer and tests.

## Starting a new gadget

1. Copy this directory to `gadgets/<your-id>/`.
2. In `manifest.toml`, set `[gadget] id`, `name`, `description` and
   `wasm`. In `Cargo.toml`, set `package.name`.
3. Change `PREFIXES` in `src/lib.rs`, which claims `tpl:` here.
4. Add `<your-id>` to the `members` list of `gadgets/Cargo.toml`.
5. Build and test it.

   ```sh
   just build-gadget <your-id>
   just test-gadget <your-id>
   ```

A debug build of the app loads the gadgets under `gadgets/` without
listing them in `gadgets/bundled.toml`. Only the ids in that file ship in
the app. The full walk-through is "From the template to a running gadget"
in `docs/api/gadget-development.md`.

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
