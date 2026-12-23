# com-example-template

This is the starting point for a new gadget. It's a working gadget that
you copy, rename and then change into your own. Along the way it shows
these parts of a gadget in `src/lib.rs`: results behind a prefix, an
entry that is always in the launcher, settings and a settings page, a
database, timers and work that takes time. Its tests are in
`src/tests.rs`.

## Starting a new gadget

Outside the Torchsnap repository, the template takes the SDK by git, at
the tag of the Torchsnap release your gadget is built for. The SDK isn't
on crates.io yet. Once it is published there, a gadget can depend on it
by version, like on any other crate.

> [!NOTE]
> The tag in these examples is the newest stable release when this
> README was last updated. Use the tag of the newest Torchsnap release
> you develop against, for the SDK and for the gadget tool alike.

These steps turn a copy into a gadget of your own.

1. Install the WebAssembly target and the gadget tool, from the same
   tag as the SDK.

   ```sh
   rustup target add wasm32-wasip2
   cargo install --git https://github.com/jakobwesthoff/torchsnap --tag v0.18.0-beta.3 torchsnap-gadget-tool
   ```

2. Copy this directory to a place of your own, such as `~/src/quotes/`.
3. In both SDK lines of `Cargo.toml`, replace `path = "../gadget-sdk"`
   with the git source the comment above them names:

   ```toml
   torchsnap-gadget-sdk = { git = "https://github.com/jakobwesthoff/torchsnap", tag = "v0.18.0-beta.3" }
   ```

4. Give the gadget its own name. In `manifest.toml`, set `id`, `name`,
   `description` and `wasm` in `[gadget]`. `wasm` names the file the
   build copies the component to, such as `quotes_gadget.wasm`. In
   `Cargo.toml`, set `package.name`, such as `quotes-gadget`.
5. Keep the template's search prefix only if your gadget needs one.
   [The search prefix](#the-search-prefix) below says what it is and
   what to change.
6. Test it and build it in its directory.

   ```sh
   cargo test --target host-tuple
   cargo torchsnap bundle
   ```

The tests name the host target because `.cargo/config.toml` makes
`wasm32-wasip2` the default. `cargo torchsnap bundle` builds the gadget
and writes `<dir>.torchsnap` next to the directory. Open that file in
Torchsnap to install the gadget, and restart Torchsnap to load it.

To build for another Torchsnap release later, change the tag in both
SDK lines and install the tool from that tag too.

### The search prefix

A search prefix is a short text at the start of a query, such as
`tpl:`. When a query starts with it, Torchsnap hands the rest of the
query to this one gadget, and the gadget's results fill the whole list.
The template has one to show how that works.

A prefix is optional. A gadget without one answers the ordinary search,
or offers entries that are always in the launcher.

If your gadget needs a prefix, replace `tpl:` with your own everywhere
it appears in `src/lib.rs` and `src/tests.rs`. The gadget guide's
[prefix rules](https://docs.torchsnap.app/development/search/#choosing-a-prefix)
say what a prefix may look like. If your gadget needs none, delete
those places instead: `PREFIXES`, the part of `query` that answers
behind the prefix, and the tests that query with `tpl:`.

## Trying your gadget in Torchsnap

Installing an archive takes a review and a restart each time, which
gets slow while you keep changing the gadget. Torchsnap also loads a
gadget from a plain directory in the folder where it keeps installed
gadgets. Link your gadget's directory into that folder, and each new
build is in Torchsnap after a restart.

The folder is `gadgets/` in Torchsnap's data directory:

- On macOS: `~/Library/Application Support/app.torchsnap/gadgets/`
- On Linux: `~/.local/share/app.torchsnap/gadgets/`, or
  `$XDG_DATA_HOME/app.torchsnap/gadgets/` when `XDG_DATA_HOME` is set

On macOS, for example:

```sh
mkdir -p ~/Library/Application\ Support/app.torchsnap/gadgets
ln -s ~/src/quotes ~/Library/Application\ Support/app.torchsnap/gadgets/quotes
```

After each change, run `cargo torchsnap build` in the gadget's
directory and restart Torchsnap. The build leaves the component and the
manifest in the directory, and Torchsnap reads its gadgets only when it
starts.

> [!NOTE]
> If you installed the same gadget as an archive before, uninstall it
> first. Torchsnap loads one gadget per id, and the installed archive
> loads instead of your build.

## Inside the Torchsnap repository

Here the template is a member of the `gadgets/` workspace and takes the
SDK by path, so it always builds against the SDK next to it.

```sh
just build-gadget com-example-template
just test-gadget com-example-template
```

A debug build of the app loads the gadgets under `gadgets/` once they're
built, so the template shows up in a debug build without being listed
in `gadgets/bundled.toml`. Only the gadgets in that file ship with the
app.

### From the template to a running gadget

A new gadget inside the repository starts from the template too.

1. Copy `gadgets/com-example-template/` to `gadgets/<your-id>/`.
2. Give it its own name and decide on its prefix, as steps 4 and 5 of
   [Starting a new gadget](#starting-a-new-gadget) describe. Keep the
   SDK lines as they are. If you keep a prefix, choose one other than
   `tpl:`. The template loads in a debug build too once it is built,
   and `just build-gadgets` and `just test` build every gadget.
3. Add `<your-id>` to the `members` list of `gadgets/Cargo.toml`.
4. Run `just build-gadget <your-id>`.
5. Start the debug app with `just start`, or quit and start it again
   when it runs. The app reads the gadgets when it starts and loads a
   new build only at the next start. A gadget it has not seen before is
   switched on.

In `gadgets/` the directory `gadgets/<your-id>/` wins over
`gadgets/<your-id>.torchsnap`, so the app loads what the last
`just build-gadget` wrote, even when an older archive of the gadget
lies beside it.

## Finding your way around the template

`src/lib.rs` opens with a list of everything the file demonstrates, and
each part has a comment where it starts. A few places are worth knowing
before you change things:

- `TemplatePlugin` holds the gadget's state, and its `impl Gadget` is
  where Torchsnap's calls to the gadget arrive.
  `define_gadget!(TemplatePlugin, views: [ToolsView])` above that block
  connects the gadget and its view to Torchsnap.
- `query` answers what the user types behind the prefix. `catalog`
  returns the entry that is always in the launcher, here "Template
  Demo".
- `update` handles everything that happens later: an action the user
  picked, a timer, a changed setting, a finished task.
- `subscriptions` returns the gadget's two timers, `heartbeat` and
  `trim-log`, whose messages reach `update`.
- `manifest.toml` declares the permission to open `https` links, the
  settings, the database migrations and the settings page. `ToolsView`
  draws the buttons on that page, and `stats` fills its statistics.

The tests are in `src/tests.rs`. They run on your own machine through
the SDK's `testing` feature, which answers every call to Torchsnap from
a fake, so you can test a gadget without the app.

## Further reading

- The [gadget development](https://docs.torchsnap.app/development/)
  pages of the docs site are the full guide for gadget authors.
  [Imports](https://docs.torchsnap.app/development/interfaces/imports/)
  there lists every host API.
- [gadget-sdk/README.md](../gadget-sdk/README.md) explains what the SDK
  gives a gadget.
