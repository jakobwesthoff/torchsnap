# torchsnap-platform

This crate is where Torchsnap talks to the operating system. Each service
the app needs, such as opening a URL, the clipboard, global shortcuts or
the tray, is a trait here, with implementations for macOS and Linux, a
recording fake for tests and one that refuses every call. It depends on
neither GPUI nor the host logic, and only the app crate depends on it.
You'll end up here when the app needs something new from the system or
when a system call behaves differently than expected.

## How it fits together

The traits and the two bundles that hold them are in `src/lib.rs`. The
bundles are split by the thread a service may run on. `Platform` holds
the `Send + Sync` services, which any thread may call. `MainThreadPlatform`
holds the services that stay on the main thread, such as the launcher
window, global shortcuts and the tray. Some systems tie these objects to
the main thread, macOS's AppKit for one. So this bundle isn't `Send`, and
the app keeps it on the GPUI foreground, which is the main thread.

Each service has a file of its own under `macos/`, `unsupported/` and
`fake/`. macOS implements every service. Linux implements a part of them
so far, under `linux/`, and `linux::build` takes the unsupported ones for
the rest. Code that is the same on macOS and Linux lives once, in
`unix/` or at the crate root.

Events that start in the OS, such as a hotkey press, a tray click or a
second launch, reach the app through `PlatformSinks`. The app hands the
sinks over once, when it builds the platform. A sink must be cheap and
must not block.

Not every system has every feature. `Platform::features` tells the UI
which ones exist, such as the Dock or the login item, so the UI leaves
out a row instead of showing an `Unsupported` error. A failed call
returns a `PlatformError` that names the trait method, such as
`Opener::open_url`, so a log line says what failed.

## Making a change

The app builds the platform once at start, in
`crates/torchsnap-app/src/app/platform.rs`. On macOS that looks like this:

```rust
let platform = torchsnap_platform::macos::platform(&sinks);
let main_thread = torchsnap_platform::macos::main_thread(&sinks)?;
```

From then on, code calls a service through its trait:

```rust
platform.opener.open_url("https://torchsnap.app", &OpenLimit::none())?;
```

To add a service, write the trait in `src/lib.rs` and add it to the
bundle of its thread. Then add one implementation each in `macos/`,
`unsupported/` and `fake/`. A Linux implementation joins in
`linux::build` once there is one.

To change how a service behaves on one system, find its file in that
system's directory. On Linux, a service can differ between desktops. The
rules for how the code chooses between them are in "Linux desktops" in
`docs/development.md`.

## Tests

Code that uses the platform is tested against `fake::Fake`. A test hands
the fake's services to the code under test, scripts the answers through
`Fake::state()` and then reads what the code did:

```rust
let fake = Fake::new();
let platform = fake.platform();
// ... run the code under test with `platform` ...
assert!(fake.calls().iter().any(|call| call.starts_with("Opener::open_url")));
```

`calls()` lists one `Trait::method args` string per call, and
`fail("Trait::method")` makes that operation fail from then on.

`just test-unit torchsnap-platform` runs the crate's unit tests. The
integration tests in `tests/` run the macOS window and appearance
services against real AppKit objects, and they run only on macOS.
`just check-portable` checks that the crate still compiles for Linux and
Windows.

## Further reading

- "Platform services" in
  [docs/development.md](../../docs/development.md#platform-services)
  covers the steps for a new service, the features and the rules for the
  fake.
- "Linux desktops" in
  [docs/development.md](../../docs/development.md#linux-desktops)
  explains how a Linux service picks its implementation per desktop.
- `src/fake/mod.rs` has `Fake` and `FakeState`, which scripts what the
  fake answers.
