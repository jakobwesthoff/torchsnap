# torchsnap-gadget-sdk

What a gadget crate depends on. It owns the `wit_bindgen::generate!` call
for the gadget world, so each gadget does not rebuild the same bindings,
and it wraps the host services in plain Rust modules.

## How it works

A gadget is a `cdylib` that builds to a WASM component. It implements the
`Gadget` trait on the type that holds its state: `start` builds the value,
the SDK keeps it while the host has the gadget enabled and hands it to
every call, and `stop` takes it back. `define_gadget!` then exports the
component's interfaces by forwarding each call to that value.

The host services are modules: `settings`, `sql_storage`, `clipboard`,
`opener`, `http`, `command`, `filesystem`, `frecency`, `time`,
`website_metadata`, `logging` and more. `use
torchsnap_gadget_sdk::prelude::*;` brings in all of them with the traits
and types a gadget needs. A service works only when `manifest.toml` grants
its permission.

The SDK builds against `wasm32-wasip2`, which `gadgets/.cargo/config.toml`
sets as the default target.

## Getting started

1. Copy `gadgets/template/` to any directory. It shows each part below
   working, and its README lists the setup: the SDK as a git dependency
   at a Torchsnap release tag, the `wasm32-wasip2` target and the
   packaging tool.

2. Implement `Gadget` and export it.

   ```rust
   use torchsnap_gadget_sdk::prelude::*;

   impl Gadget for TemplatePlugin {
       type Msg = Command;
       const PREFIXES: &'static [&'static str] = &["tpl:"];

       fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
           Ok((TemplatePlugin { settled: None }, Cmd::none()))
       }
   }

   define_gadget!(TemplatePlugin);
   ```

3. Test on the host target. The `testing` feature answers every host
   service from native fakes, and reads your `manifest.toml` with the
   host's own parser. Turn it on in the gadget's `[dev-dependencies]`.

   ```toml
   torchsnap-gadget-sdk = { git = "https://github.com/jakobwesthoff/torchsnap", tag = "v0.17.0", features = ["testing"] }
   ```

   ```rust
   let gadget = testing::start::<TemplatePlugin>().expect("the template starts");
   assert!(testing::query(&gadget, "hello").0.is_nothing());
   ```

## Where to look next

- `src/lib.rs`: the exports, the prelude and `define_gadget!`.
- `src/testing/`: the fakes and the driver (`start`, `query`, `update`,
  `stats`, `tick`).
- `docs/api/gadget-development.md`: the guide, with every host API.
