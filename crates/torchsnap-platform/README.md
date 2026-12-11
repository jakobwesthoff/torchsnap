# torchsnap-platform

The operating system services Torchsnap uses, each behind a trait. It
has a macOS implementation, a recording fake for tests and an
`unsupported` implementation that refuses every call. It depends on
neither GPUI nor a crate of the core family.

## How it works

The services come in two bundles, split by the thread they may run on.
`Platform` holds the `Send + Sync` services: `Opener`, `Clipboard`,
`LoginItem`, `SystemAppearance`, `Resources`, `SingleInstance`,
`BundleInstaller`, `AppDiscovery`, `AppLauncher`, `SystemSettings`, `Icons`,
`ApplicationLookup`, `Scripts` and `SystemInfo`. `MainThreadPlatform` holds the ones AppKit ties to the main
thread: `Screens`, `OverlayWindow` (the launcher window), `AppActivation`,
`AuxiliaryWindow`, `Hotkeys`, `Tray`, `KeyCapture` and `Alerts`.

Events that start in the OS (a hotkey press, a tray click, a second
launch) leave through `PlatformSinks`, which is given once when the
platform is built. A sink must be cheap and must not block.

A failed call returns a `PlatformError` that names the trait method, such
as `Opener::open_url`, so a log line says what failed.

`Platform::features` says which features the platform has (the Dock, the
login item, global shortcuts), so the UI leaves out a row for a feature
that does not exist instead of showing the `Unsupported` error.

## Getting started

1. Build the real services on macOS, or the ones Linux has with
   `torchsnap_platform::linux::platform(&sinks)`. The app does this in
   `crates/torchsnap-app/src/platform.rs`.

   ```rust
   let platform = torchsnap_platform::macos::platform(&sinks);
   let main_thread = torchsnap_platform::macos::main_thread(&sinks)?;
   ```

2. Call a service through its trait.

   ```rust
   platform.opener.open_url("https://torchsnap.app", &OpenLimit::none())?;
   ```

3. In a test, build a `Fake` and hand its services to the code under
   test. `calls()` lists what the code did, one `Trait::method args`
   string per call, and `fail("Trait::method")` makes that operation fail.

   ```rust
   let fake = Fake::new();
   let platform = fake.platform();
   // ... run the code under test with `platform` ...
   assert!(fake.calls().iter().any(|call| call.starts_with("Opener::open_url")));
   ```

4. To add a service, write the trait in `src/lib.rs` and one
   implementation each in `macos/`, `unsupported/` and `fake/`.

## Where to look next

- `src/lib.rs`: every trait, `Platform`, `MainThreadPlatform` and the sinks.
- `src/fake/mod.rs`: `Fake` and `FakeState`, which scripts what the fake answers.
- `src/macos/`: the real implementations.
- `src/linux/mod.rs`: the Linux `Platform`, which has `Resources` so far.
- `src/resources.rs`: the `Resources` of macOS and Linux, with an
  `InstallLayout` per system.
- `docs/development.md`, "Platform services": the same steps for a new service.
- ADR 0033: which crates this one may depend on (neither core nor GPUI).
